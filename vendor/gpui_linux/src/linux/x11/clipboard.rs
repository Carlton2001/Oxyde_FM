/*
 * Copyright 2022 - 2025 Zed Industries, Inc.
 * License: Apache-2.0
 * See LICENSE-APACHE for complete license terms
 *
 * Adapted from the x11 submodule of the arboard project https://github.com/1Password/arboard
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 *
 * Copyright 2022 The Arboard contributors
 *
 * The project to which this file belongs is licensed under either of
 * the Apache 2.0 or the MIT license at the licensee's choice. The terms
 * and conditions of the chosen license apply to this file.
 */

// More info about using the clipboard on X11:
// https://tronche.com/gui/x/icccm/sec-2.html#s-2.6
// https://freedesktop.org/wiki/ClipboardManager/

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, hash_map::Entry},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    thread_local,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex, MutexGuard, RwLock};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, NONE,
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux,
            EventMask, PropMode, Property, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT,
            SelectionNotifyEvent, SelectionRequestEvent, Time, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::linux::platform::{CLIPBOARD_IDLE_TIMEOUT, CLIPBOARD_TOTAL_TIMEOUT};
use gpui::{ClipboardItem, Image, ImageFormat, hash};
use strum::IntoEnumIterator;

type Result<T, E = Error> = std::result::Result<T, E>;

static CLIPBOARD: Mutex<Option<GlobalClipboard>> = parking_lot::const_mutex(None);

x11rb::atom_manager! {
    pub Atoms: AtomCookies {
        CLIPBOARD,
        PRIMARY,
        SECONDARY,

        CLIPBOARD_MANAGER,
        SAVE_TARGETS,
        TARGETS,
        ATOM,
        INCR,

        UTF8_STRING,
        UTF8_MIME_0: b"text/plain;charset=utf-8",
        UTF8_MIME_1: b"text/plain;charset=UTF-8",
        // Text in ISO Latin-1 encoding
        // See: https://tronche.com/gui/x/icccm/sec-2.html#s-2.6.2
        STRING,
        // Text in unknown encoding
        // See: https://tronche.com/gui/x/icccm/sec-2.html#s-2.6.2
        TEXT,
        TEXT_MIME_UNKNOWN: b"text/plain",

        // HTML: b"text/html",
        // URI_LIST: b"text/uri-list",

        PNG__MIME: ImageFormat::mime_type(ImageFormat::Png ).as_bytes(),
        JPEG_MIME: ImageFormat::mime_type(ImageFormat::Jpeg).as_bytes(),
        WEBP_MIME: ImageFormat::mime_type(ImageFormat::Webp).as_bytes(),
        GIF__MIME: ImageFormat::mime_type(ImageFormat::Gif ).as_bytes(),
        SVG__MIME: ImageFormat::mime_type(ImageFormat::Svg ).as_bytes(),
        BMP__MIME: ImageFormat::mime_type(ImageFormat::Bmp ).as_bytes(),
        TIFF_MIME: ImageFormat::mime_type(ImageFormat::Tiff).as_bytes(),
        ICO__MIME: ImageFormat::mime_type(ImageFormat::Ico ).as_bytes(),
        PNM__MIME: ImageFormat::mime_type(ImageFormat::Pnm ).as_bytes(),
        // This is just some random name for the property on our window, into which
        // the clipboard owner writes the data we requested.
        ARBOARD_CLIPBOARD,
    }
}

thread_local! {
    static ATOM_NAME_CACHE: RefCell<HashMap<Atom, &'static str>> = Default::default();
}

// Some clipboard items, like images, may take a very long time to produce a
// `SelectionNotify`. Multiple seconds long.
const LONG_TIMEOUT_DUR: Duration = Duration::from_millis(4000);
const SHORT_TIMEOUT_DUR: Duration = Duration::from_millis(10);

#[derive(Debug, PartialEq, Eq)]
enum ManagerHandoverState {
    Idle,
    InProgress,
    Finished,
}

struct GlobalClipboard {
    inner: Arc<Inner>,

    /// Join handle to the thread which serves selection requests.
    server_handle: JoinHandle<()>,
}

struct XContext {
    conn: RustConnection,
    win_id: u32,
}

struct Inner {
    /// The X display every clipboard connection uses.
    display: String,
    /// The context for the thread which serves clipboard read
    /// requests coming to us.
    server: XContext,
    atoms: Atoms,

    clipboard: Selection,
    primary: Selection,
    secondary: Selection,

    handover_state: Mutex<ManagerHandoverState>,
    handover_cv: Condvar,

    serve_stopped: AtomicBool,

    /// Oxyde
    offered: Mutex<OfferedTypes>,
    /// Oxyde: runs each time `offered` got new types.
    watcher: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// Oxyde: the `Clipboard` handles alive; the last one hands the contents over.
    handles: AtomicUsize,
}

impl XContext {
    fn new(display: &str) -> Result<Self> {
        // create a new connection to an X11 server
        let (conn, screen_num): (RustConnection, _) = RustConnection::connect(Some(display))
            .map_err(|_| {
                Error::unknown("X11 server connection timed out because it was unreachable")
            })?;
        let screen = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or(Error::unknown("no screen found"))?;
        let win_id = conn.generate_id().map_err(into_unknown)?;

        let event_mask =
            // Just in case that some program reports SelectionNotify events
            // with XCB_EVENT_MASK_PROPERTY_CHANGE mask.
            EventMask::PROPERTY_CHANGE |
            // To receive DestroyNotify event and stop the message loop.
            EventMask::STRUCTURE_NOTIFY;
        // create the window
        conn.create_window(
            // copy as much as possible from the parent, because no other specific input is needed
            COPY_DEPTH_FROM_PARENT,
            win_id,
            screen.root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::COPY_FROM_PARENT,
            COPY_FROM_PARENT,
            // don't subscribe to any special events because we are requesting everything we need ourselves
            &CreateWindowAux::new().event_mask(event_mask),
        )
        .map_err(into_unknown)?;
        conn.flush().map_err(into_unknown)?;

        Ok(Self { conn, win_id })
    }
}

#[derive(Default)]
struct Selection {
    data: RwLock<Option<Vec<ClipboardData>>>,
    /// Mutex around nothing to use with the below condvar.
    mutex: Mutex<()>,
    /// A condvar that is notified when the contents of this clipboard are changed.
    ///
    /// This is associated with `Self::mutex`.
    data_changed: Condvar,
}

#[derive(Debug, Clone)]
struct ClipboardData {
    bytes: Vec<u8>,

    /// The atom representing the format in which the data is encoded.
    format: Atom,
}

/// Oxyde: a chunk every X server accepts in one request; the usual limit without the
/// BIG-REQUESTS extension is 256 KiB.
const INCR_CHUNK: usize = 192 * 1024;
const MAX_INCR_TRANSFERS: usize = 8;
/// Oxyde: what is reserved ahead for an announced `INCR` transfer at most.
const MAX_INCR_RESERVE: usize = 16 * 1024 * 1024;

/// Oxyde: data sent to another client chunk by chunk. Upstream sent everything at once: an
/// image over the server's request limit (16 MiB) stopped the clipboard's thread.
struct IncrTransfer {
    requestor: Window,
    property: Atom,
    target: Atom,
    bytes: Vec<u8>,
    sent: usize,
}

/// Oxyde: the bounds of a read made off the interface thread.
#[derive(Clone, Copy)]
struct ReadBounds {
    limit: usize,
    idle: Duration,
    total: Duration,
}

/// Oxyde: the types of the CLIPBOARD selection as its owner last told them.
#[derive(Default)]
struct OfferedTypes {
    /// Counts the changes of owner: an answer for an earlier one is dropped.
    generation: u64,
    /// None until the owner has answered.
    types: Option<Vec<String>>,
    /// Whether this application is the owner.
    own: bool,
}

/// Oxyde: the clipboard of the display, read on any thread through a connection of its
/// own.
struct X11Source(Arc<Inner>);

impl gpui::ClipboardSource for X11Source {
    fn owned(&self) -> bool {
        self.0.is_owner(ClipboardKind::Clipboard).unwrap_or(false)
    }

    fn types(&self) -> std::io::Result<Vec<String>> {
        self.0.offered_types().map_err(io_error)
    }

    fn read(&self, mime_type: &str, limit: usize) -> std::io::Result<Vec<u8>> {
        self.0.read_type(mime_type, limit).map_err(io_error)
    }
}

/// Oxyde: a failed read as the interface tells them apart.
fn io_error(error: Error) -> std::io::Error {
    match error {
        Error::TooLarge => std::io::ErrorKind::FileTooLarge.into(),
        Error::TimedOut => std::io::ErrorKind::TimedOut.into(),
        Error::ContentNotAvailable => std::io::ErrorKind::NotFound.into(),
        error => std::io::Error::other(error.to_string()),
    }
}

enum ReadSelNotifyResult {
    GotData(ClipboardData),
    IncrStarted,
    EventNotRecognized,
}

impl Inner {
    fn new(display: &str) -> Result<Self> {
        let server = XContext::new(display)?;
        let atoms = Atoms::new(&server.conn)
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?;

        Ok(Self {
            display: display.to_owned(),
            server,
            atoms,
            clipboard: Selection::default(),
            primary: Selection::default(),
            secondary: Selection::default(),
            handover_state: Mutex::new(ManagerHandoverState::Idle),
            handover_cv: Condvar::new(),
            serve_stopped: AtomicBool::new(false),
            offered: Mutex::default(),
            watcher: Mutex::new(None),
            handles: AtomicUsize::new(0),
        })
    }

    fn write(
        &self,
        data: Vec<ClipboardData>,
        selection: ClipboardKind,
        wait: WaitConfig,
    ) -> Result<()> {
        if self.serve_stopped.load(Ordering::Relaxed) {
            return Err(Error::unknown(
                "The clipboard handler thread seems to have stopped. Logging messages may reveal the cause. (See the `log` crate.)",
            ));
        }

        let server_win = self.server.win_id;

        // ICCCM version 2, section 2.6.1.3 states that we should re-assert ownership whenever data
        // changes.
        self.server
            .conn
            .set_selection_owner(server_win, self.atom_of(selection), Time::CURRENT_TIME)
            .map_err(|_| Error::ClipboardOccupied)?;

        self.server.conn.flush().map_err(into_unknown)?;

        // Just setting the data, and the `serve_requests` will take care of the rest.
        // Oxyde: this application's own types are told here, not asked.
        if matches!(selection, ClipboardKind::Clipboard) {
            let names = data
                .iter()
                .map(|data| self.atom_name(data.format).to_owned())
                .collect();
            let mut offered = self.offered.lock();
            offered.generation += 1;
            offered.types = Some(names);
            offered.own = true;
            drop(offered);
            self.tell_watcher();
        }

        let selection = self.selection_of(selection);
        let mut data_guard = selection.data.write();
        *data_guard = Some(data);

        // Lock the mutex to both ensure that no wakers of `data_changed` can wake us between
        // dropping the `data_guard` and calling `wait[_for]` and that we don't we wake other
        // threads in that position.
        let mut guard = selection.mutex.lock();

        // Notify any existing waiting threads that we have changed the data in the selection.
        // It is important that the mutex is locked to prevent this notification getting lost.
        selection.data_changed.notify_all();

        match wait {
            WaitConfig::None => {}
            WaitConfig::Forever => {
                drop(data_guard);
                selection.data_changed.wait(&mut guard);
            }
            WaitConfig::Until(deadline) => {
                drop(data_guard);
                selection.data_changed.wait_until(&mut guard, deadline);
            }
        }

        Ok(())
    }

    /// `formats` must be a slice of atoms, where each atom represents a target format.
    /// The first format from `formats`, which the clipboard owner supports will be the
    /// format of the return value.
    fn read(&self, formats: &[Atom], selection: ClipboardKind) -> Result<ClipboardData> {
        // if we are the current owner, we can get the current clipboard ourselves
        if self.is_owner(selection)? {
            let data = self.selection_of(selection).data.read();
            if let Some(data_list) = &*data {
                for data in data_list {
                    for format in formats {
                        if *format == data.format {
                            return Ok(data.clone());
                        }
                    }
                }
            }
            return Err(Error::ContentNotAvailable);
        }
        let reader = XContext::new(&self.display)?;

        let highest_precedence_format =
            match self.read_single(&reader, selection, self.atoms.TARGETS) {
                Err(err) => {
                    log::trace!("Clipboard TARGETS query failed with {err:?}");
                    None
                }
                Ok(ClipboardData { bytes, format }) => {
                    if format == self.atoms.ATOM {
                        let available_formats = Self::parse_formats(&bytes);
                        formats
                            .iter()
                            .find(|format| available_formats.contains(format))
                    } else {
                        log::trace!(
                            "Unexpected clipboard TARGETS format {}",
                            self.atom_name(format)
                        );
                        None
                    }
                }
            };

        if let Some(&format) = highest_precedence_format {
            let data = self.read_single(&reader, selection, format)?;
            if !formats.contains(&data.format) {
                // This shouldn't happen since the format is from the TARGETS list.
                log::trace!(
                    "Conversion to {} responded with {} which is not supported",
                    self.atom_name(format),
                    self.atom_name(data.format),
                );
                return Err(Error::ConversionFailure);
            }
            return Ok(data);
        }

        log::trace!("Falling back on attempting to convert clipboard to each format.");
        for format in formats {
            match self.read_single(&reader, selection, *format) {
                Ok(data) => {
                    if formats.contains(&data.format) {
                        return Ok(data);
                    } else {
                        log::trace!(
                            "Conversion to {} responded with {} which is not supported",
                            self.atom_name(*format),
                            self.atom_name(data.format),
                        );
                        continue;
                    }
                }
                Err(Error::ContentNotAvailable) => {
                    continue;
                }
                Err(e) => {
                    log::trace!("Conversion to {} failed: {}", self.atom_name(*format), e);
                    return Err(e);
                }
            }
        }
        log::trace!("All conversions to supported formats failed.");
        Err(Error::ContentNotAvailable)
    }

    /// Oxyde: has the server tell each change of the clipboard's owner to the thread
    /// which serves it.
    fn watch_owner(&self) -> Result<()> {
        self.server
            .conn
            .xfixes_query_version(5, 0)
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?;
        self.server
            .conn
            .xfixes_select_selection_input(
                self.server.win_id,
                self.atoms.CLIPBOARD,
                SelectionEventMask::SET_SELECTION_OWNER
                    | SelectionEventMask::SELECTION_WINDOW_DESTROY
                    | SelectionEventMask::SELECTION_CLIENT_CLOSE,
            )
            .map_err(into_unknown)?;
        self.server.conn.flush().map_err(into_unknown)
    }

    /// Oxyde: the owner changed. Its types are asked once, on a thread of their own:
    /// this application goes on serving, and an owner that never answers holds only that
    /// thread, for the time of one bounded request.
    fn owner_changed(self: &Arc<Self>) {
        let owner = match self
            .server
            .conn
            .get_selection_owner(self.atoms.CLIPBOARD)
            .map_err(into_unknown)
            .and_then(|cookie| cookie.reply().map_err(into_unknown))
        {
            Ok(reply) => reply.owner,
            Err(error) => {
                log::warn!("Failed to ask for the clipboard's owner: {error}");
                return;
            }
        };
        // Told by `write`.
        if owner == self.server.win_id {
            return;
        }
        let generation = {
            let mut offered = self.offered.lock();
            offered.generation += 1;
            offered.types = (owner == NONE).then(Vec::new);
            offered.own = false;
            offered.generation
        };
        if owner == NONE {
            self.tell_watcher();
            return;
        }
        let inner = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("Clipboard types".to_owned())
            .spawn(move || {
                let types = match inner.offered_types() {
                    Ok(types) => types,
                    Err(error) => {
                        log::debug!("The clipboard's types are unknown: {error}");
                        return;
                    }
                };
                let mut offered = inner.offered.lock();
                if offered.generation == generation {
                    offered.types = Some(types);
                    drop(offered);
                    inner.tell_watcher();
                }
            });
        if let Err(error) = spawned {
            log::warn!("Failed to ask for the clipboard's types: {error}");
        }
    }

    /// Oxyde
    fn tell_watcher(&self) {
        if let Some(watcher) = self.watcher.lock().as_ref() {
            watcher();
        }
    }

    /// Oxyde: the names of the types the clipboard is offered as, asked from its owner.
    fn offered_types(&self) -> Result<Vec<String>> {
        let formats = if self.is_owner(ClipboardKind::Clipboard)? {
            let data = self.clipboard.data.read();
            data.iter().flatten().map(|data| data.format).collect()
        } else {
            let owner = self
                .server
                .conn
                .get_selection_owner(self.atoms.CLIPBOARD)
                .map_err(into_unknown)?
                .reply()
                .map_err(into_unknown)?
                .owner;
            if owner == NONE {
                return Ok(Vec::new());
            }
            let reader = XContext::new(&self.display)?;
            let bounds = ReadBounds {
                limit: 64 * 1024,
                idle: LONG_TIMEOUT_DUR,
                total: LONG_TIMEOUT_DUR,
            };
            let targets = self.read_bounded(
                &reader,
                ClipboardKind::Clipboard,
                self.atoms.TARGETS,
                Some(bounds),
            )?;
            Self::parse_formats(&targets.bytes)
        };
        let mut names = Vec::with_capacity(formats.len());
        for format in formats {
            let reply = self
                .server
                .conn
                .get_atom_name(format)
                .map_err(into_unknown)?
                .reply()
                .map_err(into_unknown)?;
            names.push(String::from_utf8_lossy(&reply.name).into_owned());
        }
        Ok(names)
    }

    /// Oxyde: the clipboard as `mime_type`, up to `limit` bytes.
    fn read_type(&self, mime_type: &str, limit: usize) -> Result<Vec<u8>> {
        let format = self
            .server
            .conn
            .intern_atom(false, mime_type.as_bytes())
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?
            .atom;
        if self.is_owner(ClipboardKind::Clipboard)? {
            let data = self.read(&[format], ClipboardKind::Clipboard)?;
            if data.bytes.len() > limit {
                return Err(Error::TooLarge);
            }
            return Ok(data.bytes);
        }
        let reader = XContext::new(&self.display)?;
        let bounds = ReadBounds {
            limit,
            idle: CLIPBOARD_IDLE_TIMEOUT,
            total: CLIPBOARD_TOTAL_TIMEOUT,
        };
        let data = self.read_bounded(&reader, ClipboardKind::Clipboard, format, Some(bounds))?;
        Ok(data.bytes)
    }

    fn parse_formats(bytes: &[u8]) -> Vec<Atom> {
        bytes
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect()
    }

    fn read_single(
        &self,
        reader: &XContext,
        selection: ClipboardKind,
        target_format: Atom,
    ) -> Result<ClipboardData> {
        self.read_bounded(reader, selection, target_format, None)
    }

    /// Oxyde: with `bounds`, the data is limited in size and the owner is given longer
    /// between two segments of an `INCR` transfer.
    fn read_bounded(
        &self,
        reader: &XContext,
        selection: ClipboardKind,
        target_format: Atom,
        bounds: Option<ReadBounds>,
    ) -> Result<ClipboardData> {
        // Delete the property so that we can detect (using property notify)
        // when the selection owner receives our request.
        reader
            .conn
            .delete_property(reader.win_id, self.atoms.ARBOARD_CLIPBOARD)
            .map_err(into_unknown)?;

        // request to convert the clipboard selection to our data type(s)
        reader
            .conn
            .convert_selection(
                reader.win_id,
                self.atom_of(selection),
                target_format,
                self.atoms.ARBOARD_CLIPBOARD,
                Time::CURRENT_TIME,
            )
            .map_err(into_unknown)?;
        reader.conn.sync().map_err(into_unknown)?;

        log::trace!("Finished `convert_selection`");

        let mut incr_data: Vec<u8> = Vec::new();
        let mut using_incr = false;

        let idle = bounds.map(|bounds| bounds.idle);
        let hard_end = bounds.map(|bounds| Instant::now() + bounds.total);
        let mut timeout_end = Instant::now() + idle.unwrap_or(LONG_TIMEOUT_DUR);

        while Instant::now() < timeout_end && hard_end.is_none_or(|end| Instant::now() < end) {
            let event = reader.conn.poll_for_event().map_err(into_unknown)?;
            let event = match event {
                Some(e) => e,
                None => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
            };
            match event {
                // The first response after requesting a selection.
                Event::SelectionNotify(event) => {
                    log::trace!("Read SelectionNotify");
                    let result = self.handle_read_selection_notify(
                        reader,
                        target_format,
                        &mut using_incr,
                        &mut incr_data,
                        event,
                        bounds.map(|bounds| bounds.limit),
                    )?;
                    match result {
                        ReadSelNotifyResult::GotData(data) => {
                            if bounds.is_some_and(|bounds| data.bytes.len() > bounds.limit) {
                                return Err(Error::TooLarge);
                            }
                            return Ok(data);
                        }
                        ReadSelNotifyResult::IncrStarted => {
                            // This means we received an indication that an the
                            // data is going to be sent INCRementally. Let's
                            // reset our timeout.
                            match idle {
                                Some(idle) => timeout_end = Instant::now() + idle,
                                None => timeout_end += SHORT_TIMEOUT_DUR,
                            }
                        }
                        ReadSelNotifyResult::EventNotRecognized => (),
                    }
                }
                // If the previous SelectionNotify event specified that the data
                // will be sent in INCR segments, each segment is transferred in
                // a PropertyNotify event.
                Event::PropertyNotify(event) => {
                    let received = incr_data.len();
                    let result = self.handle_read_property_notify(
                        reader,
                        target_format,
                        using_incr,
                        &mut incr_data,
                        &mut timeout_end,
                        event,
                    )?;
                    if let Some(bounds) = bounds {
                        if incr_data.len() > bounds.limit {
                            return Err(Error::TooLarge);
                        }
                        if incr_data.len() > received {
                            timeout_end = Instant::now() + bounds.idle;
                        }
                    }
                    if result {
                        return Ok(ClipboardData {
                            bytes: incr_data,
                            format: target_format,
                        });
                    }
                }
                _ => log::trace!(
                    "An unexpected event arrived while reading the clipboard: {:?}",
                    event
                ),
            }
        }
        log::info!("Time-out hit while reading the clipboard.");
        if bounds.is_some() {
            return Err(Error::TimedOut);
        }
        Err(Error::ContentNotAvailable)
    }

    fn atom_of(&self, selection: ClipboardKind) -> Atom {
        match selection {
            ClipboardKind::Clipboard => self.atoms.CLIPBOARD,
            ClipboardKind::Primary => self.atoms.PRIMARY,
            ClipboardKind::Secondary => self.atoms.SECONDARY,
        }
    }

    fn selection_of(&self, selection: ClipboardKind) -> &Selection {
        match selection {
            ClipboardKind::Clipboard => &self.clipboard,
            ClipboardKind::Primary => &self.primary,
            ClipboardKind::Secondary => &self.secondary,
        }
    }

    fn kind_of(&self, atom: Atom) -> Option<ClipboardKind> {
        match atom {
            a if a == self.atoms.CLIPBOARD => Some(ClipboardKind::Clipboard),
            a if a == self.atoms.PRIMARY => Some(ClipboardKind::Primary),
            a if a == self.atoms.SECONDARY => Some(ClipboardKind::Secondary),
            _ => None,
        }
    }

    fn is_owner(&self, selection: ClipboardKind) -> Result<bool> {
        let current = self
            .server
            .conn
            .get_selection_owner(self.atom_of(selection))
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?
            .owner;

        Ok(current == self.server.win_id)
    }

    fn query_atom_name(&self, atom: x11rb::protocol::xproto::Atom) -> Result<String> {
        String::from_utf8(
            self.server
                .conn
                .get_atom_name(atom)
                .map_err(into_unknown)?
                .reply()
                .map_err(into_unknown)?
                .name,
        )
        .map_err(into_unknown)
    }

    fn atom_name(&self, atom: x11rb::protocol::xproto::Atom) -> &'static str {
        ATOM_NAME_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            match cache.entry(atom) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    let s = self
                        .query_atom_name(atom)
                        .map(|s| Box::leak(s.into_boxed_str()) as &str)
                        .unwrap_or("FAILED-TO-GET-THE-ATOM-NAME");
                    entry.insert(s);
                    s
                }
            }
        })
    }

    fn handle_read_selection_notify(
        &self,
        reader: &XContext,
        target_format: u32,
        using_incr: &mut bool,
        incr_data: &mut Vec<u8>,
        event: SelectionNotifyEvent,
        limit: Option<usize>,
    ) -> Result<ReadSelNotifyResult> {
        // The property being set to NONE means that the `convert_selection`
        // failed.

        // According to: https://tronche.com/gui/x/icccm/sec-2.html#s-2.4
        // the target must be set to the same as what we requested.
        if event.property == NONE || event.target != target_format {
            return Err(Error::ContentNotAvailable);
        }
        if self.kind_of(event.selection).is_none() {
            log::info!(
                "Received a SelectionNotify for a selection other than CLIPBOARD, PRIMARY or SECONDARY. This is unexpected."
            );
            return Ok(ReadSelNotifyResult::EventNotRecognized);
        }
        if *using_incr {
            log::warn!("Received a SelectionNotify while already expecting INCR segments.");
            return Ok(ReadSelNotifyResult::EventNotRecognized);
        }
        // Accept any property type. The property type will typically match the format type except
        // when it is `TARGETS` in which case it is `ATOM`. `ANY` is provided to handle the case
        // where the clipboard is not convertible to the requested format. In this case
        // `reply.type_` will have format information, but `bytes` will only be non-empty if `ANY`
        // is provided.
        let property_type = AtomEnum::ANY;
        // request the selection
        let reply = reader
            .conn
            .get_property(
                true,
                event.requestor,
                event.property,
                property_type,
                0,
                u32::MAX / 4,
            )
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?;

        // we found something
        if reply.type_ == self.atoms.INCR {
            // Oxyde: the read above, with `ANY`, deleted the property, which asks for the
            // first segment. Upstream read it again for the size, and found nothing.
            let announced = reply
                .value32()
                .and_then(|mut vals| vals.next())
                .unwrap_or(0) as usize;
            log::trace!("Receiving INCR segments");
            *using_incr = true;
            // Oxyde: that size is the owner's word: refused at once past the limit, and
            // never reserved whole.
            if limit.is_some_and(|limit| announced > limit) {
                return Err(Error::TooLarge);
            }
            incr_data.reserve(announced.min(MAX_INCR_RESERVE));
            Ok(ReadSelNotifyResult::IncrStarted)
        } else {
            Ok(ReadSelNotifyResult::GotData(ClipboardData {
                bytes: reply.value,
                format: reply.type_,
            }))
        }
    }

    /// Returns Ok(true) when the incr_data is ready
    fn handle_read_property_notify(
        &self,
        reader: &XContext,
        target_format: u32,
        using_incr: bool,
        incr_data: &mut Vec<u8>,
        timeout_end: &mut Instant,
        event: PropertyNotifyEvent,
    ) -> Result<bool> {
        if event.atom != self.atoms.ARBOARD_CLIPBOARD || event.state != Property::NEW_VALUE {
            return Ok(false);
        }
        if !using_incr {
            // This must mean the selection owner received our request, and is
            // now preparing the data
            return Ok(false);
        }
        let reply = reader
            .conn
            .get_property(
                true,
                event.window,
                event.atom,
                if target_format == self.atoms.TARGETS {
                    self.atoms.ATOM
                } else {
                    target_format
                },
                0,
                u32::MAX / 4,
            )
            .map_err(into_unknown)?
            .reply()
            .map_err(into_unknown)?;

        // log::trace!("Received segment. value_len {}", reply.value_len,);
        if reply.value_len == 0 {
            // This indicates that all the data has been sent.
            return Ok(true);
        }
        incr_data.extend(reply.value);

        // Let's reset our timeout, since we received a valid chunk.
        *timeout_end = Instant::now() + SHORT_TIMEOUT_DUR;

        // Not yet complete
        Ok(false)
    }

    fn handle_selection_request(
        &self,
        event: SelectionRequestEvent,
        transfers: &mut Vec<IncrTransfer>,
    ) -> Result<()> {
        let selection = match self.kind_of(event.selection) {
            Some(kind) => kind,
            None => {
                log::warn!(
                    "Received a selection request to a selection other than the CLIPBOARD, PRIMARY or SECONDARY. This is unexpected."
                );
                return Ok(());
            }
        };

        let success;
        // we are asked for a list of supported conversion targets
        if event.target == self.atoms.TARGETS {
            log::trace!(
                "Handling TARGETS, dst property is {}",
                self.atom_name(event.property)
            );
            let mut targets = Vec::with_capacity(10);
            targets.push(self.atoms.TARGETS);
            targets.push(self.atoms.SAVE_TARGETS);
            let data = self.selection_of(selection).data.read();
            if let Some(data_list) = &*data {
                for data in data_list {
                    targets.push(data.format);
                    if data.format == self.atoms.UTF8_STRING {
                        // When we are storing a UTF8 string,
                        // add all equivalent formats to the supported targets
                        targets.push(self.atoms.UTF8_MIME_0);
                        targets.push(self.atoms.UTF8_MIME_1);
                    }
                }
            }
            self.server
                .conn
                .change_property32(
                    PropMode::REPLACE,
                    event.requestor,
                    event.property,
                    // TODO: change to `AtomEnum::ATOM`
                    self.atoms.ATOM,
                    &targets,
                )
                .map_err(into_unknown)?;
            self.server.conn.flush().map_err(into_unknown)?;
            success = true;
        } else {
            log::trace!("Handling request for (probably) the clipboard contents.");
            let data = self.selection_of(selection).data.read();
            if let Some(data_list) = &*data {
                success = match data_list.iter().find(|d| d.format == event.target) {
                    // Oxyde: more than one request can carry goes in chunks.
                    Some(data) if data.bytes.len() > INCR_CHUNK => {
                        self.start_transfer(&event, data.bytes.clone(), transfers)?;
                        true
                    }
                    Some(data) => {
                        self.server
                            .conn
                            .change_property8(
                                PropMode::REPLACE,
                                event.requestor,
                                event.property,
                                event.target,
                                &data.bytes,
                            )
                            .map_err(into_unknown)?;
                        self.server.conn.flush().map_err(into_unknown)?;
                        true
                    }
                    None => false,
                };
            } else {
                // This must mean that we lost ownership of the data
                // since the other side requested the selection.
                // Let's respond with the property set to none.
                success = false;
            }
        }
        // on failure we notify the requester of it
        let property = if success {
            event.property
        } else {
            AtomEnum::NONE.into()
        };
        // tell the requestor that we finished sending data
        self.server
            .conn
            .send_event(
                false,
                event.requestor,
                EventMask::NO_EVENT,
                SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: event.sequence,
                    time: event.time,
                    requestor: event.requestor,
                    selection: event.selection,
                    target: event.target,
                    property,
                },
            )
            .map_err(into_unknown)?;

        self.server.conn.flush().map_err(into_unknown)
    }

    /// Oxyde: announces an INCR transfer (ICCCM 2.7.2). The requestor deletes the property
    /// to ask for each chunk.
    fn start_transfer(
        &self,
        event: &SelectionRequestEvent,
        bytes: Vec<u8>,
        transfers: &mut Vec<IncrTransfer>,
    ) -> Result<()> {
        let conn = &self.server.conn;
        conn.change_window_attributes(
            event.requestor,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(into_unknown)?;
        conn.change_property32(
            PropMode::REPLACE,
            event.requestor,
            event.property,
            self.atoms.INCR,
            &[bytes.len() as u32],
        )
        .map_err(into_unknown)?;
        // A request for the same property replaces one its requestor gave up; the oldest
        // goes when others were left unfinished.
        transfers.retain(|transfer| {
            (transfer.requestor, transfer.property) != (event.requestor, event.property)
        });
        if transfers.len() >= MAX_INCR_TRANSFERS {
            transfers.remove(0);
        }
        transfers.push(IncrTransfer {
            requestor: event.requestor,
            property: event.property,
            target: event.target,
            bytes,
            sent: 0,
        });
        Ok(())
    }

    /// Oxyde: writes the next chunk of a transfer whose property was just deleted, then an
    /// empty one that ends it.
    fn continue_transfer(
        &self,
        event: &PropertyNotifyEvent,
        transfers: &mut Vec<IncrTransfer>,
    ) -> Result<()> {
        if event.state != Property::DELETE {
            return Ok(());
        }
        let Some(index) = transfers.iter().position(|transfer| {
            (transfer.requestor, transfer.property) == (event.window, event.atom)
        }) else {
            return Ok(());
        };
        let transfer = &mut transfers[index];
        let end = (transfer.sent + INCR_CHUNK).min(transfer.bytes.len());
        let chunk = &transfer.bytes[transfer.sent..end];
        let conn = &self.server.conn;
        conn.change_property8(
            PropMode::REPLACE,
            transfer.requestor,
            transfer.property,
            transfer.target,
            chunk,
        )
        .map_err(into_unknown)?;
        let finished = chunk.is_empty();
        transfer.sent = end;
        if finished {
            let requestor = transfers.remove(index).requestor;
            if !transfers
                .iter()
                .any(|transfer| transfer.requestor == requestor)
            {
                conn.change_window_attributes(
                    requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                )
                .map_err(into_unknown)?;
            }
        }
        conn.flush().map_err(into_unknown)
    }

    fn ask_clipboard_manager_to_request_our_data(&self) -> Result<()> {
        if self.server.win_id == 0 {
            // This shouldn't really ever happen but let's just check.
            log::error!("The server's window id was 0. This is unexpected");
            return Ok(());
        }

        if !self.is_owner(ClipboardKind::Clipboard)? {
            // We are not owning the clipboard, nothing to do.
            return Ok(());
        }
        if self
            .selection_of(ClipboardKind::Clipboard)
            .data
            .read()
            .is_none()
        {
            // If we don't have any data, there's nothing to do.
            return Ok(());
        }

        // It's important that we lock the state before sending the request
        // because we don't want the request server thread to lock the state
        // after the request but before we can lock it here.
        let mut handover_state = self.handover_state.lock();

        log::trace!("Sending the data to the clipboard manager");
        self.server
            .conn
            .convert_selection(
                self.server.win_id,
                self.atoms.CLIPBOARD_MANAGER,
                self.atoms.SAVE_TARGETS,
                self.atoms.ARBOARD_CLIPBOARD,
                Time::CURRENT_TIME,
            )
            .map_err(into_unknown)?;
        self.server.conn.flush().map_err(into_unknown)?;

        *handover_state = ManagerHandoverState::InProgress;
        let max_handover_duration = Duration::from_millis(100);

        // Note that we are using a parking_lot condvar here, which doesn't wake up
        // spuriously
        let result = self
            .handover_cv
            .wait_for(&mut handover_state, max_handover_duration);

        if *handover_state == ManagerHandoverState::Finished {
            return Ok(());
        }
        if result.timed_out() {
            log::warn!(
                "Could not hand the clipboard contents over to the clipboard manager. The request timed out."
            );
            return Ok(());
        }

        Err(Error::unknown(
            "The handover was not finished and the condvar didn't time out, yet the condvar wait ended. This should be unreachable.",
        ))
    }
}

fn serve_requests(context: Arc<Inner>) -> Result<(), Box<dyn std::error::Error>> {
    fn handover_finished(clip: &Arc<Inner>, mut handover_state: MutexGuard<ManagerHandoverState>) {
        log::trace!("Finishing clipboard manager handover.");
        *handover_state = ManagerHandoverState::Finished;

        // Not sure if unlocking the mutex is necessary here but better safe than sorry.
        drop(handover_state);

        clip.handover_cv.notify_all();
    }

    log::trace!("Started serve requests thread.");

    let _guard = gpui_util::defer(|| {
        context.serve_stopped.store(true, Ordering::Relaxed);
    });

    let mut written = false;
    let mut notified = false;
    let mut transfers = Vec::new();

    loop {
        match context.server.conn.wait_for_event().map_err(into_unknown)? {
            Event::DestroyNotify(_) => {
                // This window is being destroyed.
                log::trace!("Clipboard server window is being destroyed x_x");
                return Ok(());
            }
            Event::SelectionClear(event) => {
                // TODO: check if this works
                // Someone else has new content in the clipboard, so it is
                // notifying us that we should delete our data now.
                log::trace!("Somebody else owns the clipboard now");

                if let Some(selection) = context.kind_of(event.selection) {
                    let selection = context.selection_of(selection);
                    let mut data_guard = selection.data.write();
                    *data_guard = None;

                    // It is important that this mutex is locked at the time of calling
                    // `notify_all` to prevent notifications getting lost in case the sleeping
                    // thread has unlocked its `data_guard` and is just about to sleep.
                    // It is also important that the RwLock is kept write-locked for the same
                    // reason.
                    let _guard = selection.mutex.lock();
                    selection.data_changed.notify_all();
                }
            }
            Event::SelectionRequest(event) => {
                log::trace!(
                    "SelectionRequest - selection is: {}, target is {}",
                    context.atom_name(event.selection),
                    context.atom_name(event.target),
                );
                // Someone is requesting the clipboard content from us.
                context
                    .handle_selection_request(event, &mut transfers)
                    .map_err(into_unknown)?;

                // if we are in the progress of saving to the clipboard manager
                // make sure we save that we have finished writing
                let handover_state = context.handover_state.lock();
                if *handover_state == ManagerHandoverState::InProgress {
                    // Only set written, when the actual contents were written,
                    // not just a response to what TARGETS we have.
                    if event.target != context.atoms.TARGETS {
                        log::trace!("The contents were written to the clipboard manager.");
                        written = true;
                        // if we have written and notified, make sure to notify that we are done
                        if notified {
                            handover_finished(&context, handover_state);
                        }
                    }
                }
            }
            // Oxyde
            Event::XfixesSelectionNotify(_) => context.owner_changed(),
            Event::PropertyNotify(event) => {
                context
                    .continue_transfer(&event, &mut transfers)
                    .map_err(into_unknown)?;
            }
            Event::SelectionNotify(event) => {
                // We've requested the clipboard content and this is the answer.
                // Considering that this thread is not responsible for reading
                // clipboard contents, this must come from the clipboard manager
                // signaling that the data was handed over successfully.
                if event.selection != context.atoms.CLIPBOARD_MANAGER {
                    log::error!(
                        "Received a `SelectionNotify` from a selection other than the CLIPBOARD_MANAGER. This is unexpected in this thread."
                    );
                    continue;
                }
                let handover_state = context.handover_state.lock();
                if *handover_state == ManagerHandoverState::InProgress {
                    // Note that some clipboard managers send a selection notify
                    // before even sending a request for the actual contents.
                    // (That's why we use the "notified" & "written" flags)
                    log::trace!(
                        "The clipboard manager indicated that it's done requesting the contents from us."
                    );
                    notified = true;

                    // One would think that we could also finish if the property
                    // here is set 0, because that indicates failure. However
                    // this is not the case; for example on KDE plasma 5.18, we
                    // immediately get a SelectionNotify with property set to 0,
                    // but following that, we also get a valid SelectionRequest
                    // from the clipboard manager.
                    if written {
                        handover_finished(&context, handover_state);
                    }
                }
            }
            _event => {
                // May be useful for debugging but nothing else really.
                //log::trace!("Received unwanted event: {:?}", event);
            }
        }
    }
}

pub(crate) struct Clipboard {
    inner: Arc<Inner>,
}

impl Clipboard {
    /// Returns the process's clipboard, connecting it to `display` if it doesn't exist yet.
    pub(crate) fn new(display: &str) -> Result<Self> {
        let mut global_cb = CLIPBOARD.lock();
        if let Some(global_cb) = &*global_cb {
            global_cb.inner.handles.fetch_add(1, Ordering::Relaxed);
            return Ok(Self {
                inner: Arc::clone(&global_cb.inner),
            });
        }
        // At this point we know that the clipboard does not exist.
        let ctx = Arc::new(Inner::new(display)?);
        let join_handle = std::thread::Builder::new()
            .name("Clipboard".to_owned())
            .spawn({
                let ctx = Arc::clone(&ctx);
                move || {
                    if let Err(error) = serve_requests(ctx) {
                        log::error!("Worker thread errored with: {}", error);
                    }
                }
            })
            .unwrap();
        *global_cb = Some(GlobalClipboard {
            inner: Arc::clone(&ctx),
            server_handle: join_handle,
        });
        ctx.handles.fetch_add(1, Ordering::Relaxed);
        Ok(Self { inner: ctx })
    }

    pub(crate) fn set_text(
        &self,
        message: Cow<'_, str>,
        selection: ClipboardKind,
        wait: WaitConfig,
    ) -> Result<()> {
        let data = vec![ClipboardData {
            bytes: message.into_owned().into_bytes(),
            format: self.inner.atoms.UTF8_STRING,
        }];
        self.inner.write(data, selection, wait)
    }

    fn image_format_atom(&self, format: ImageFormat) -> Atom {
        match format {
            ImageFormat::Png => self.inner.atoms.PNG__MIME,
            ImageFormat::Jpeg => self.inner.atoms.JPEG_MIME,
            ImageFormat::Webp => self.inner.atoms.WEBP_MIME,
            ImageFormat::Gif => self.inner.atoms.GIF__MIME,
            ImageFormat::Svg => self.inner.atoms.SVG__MIME,
            ImageFormat::Bmp => self.inner.atoms.BMP__MIME,
            ImageFormat::Tiff => self.inner.atoms.TIFF_MIME,
            ImageFormat::Ico => self.inner.atoms.ICO__MIME,
            ImageFormat::Pnm => self.inner.atoms.PNM__MIME,
        }
    }

    pub(crate) fn set_image(
        &self,
        image: Image,
        selection: ClipboardKind,
        wait: WaitConfig,
    ) -> Result<()> {
        let format = self.image_format_atom(image.format);
        let data = vec![ClipboardData {
            bytes: image.bytes,
            // Oxyde: upstream announced PNG whatever the format.
            format,
        }];
        self.inner.write(data, selection, wait)
    }

    pub(crate) fn get_any(&self, selection: ClipboardKind) -> Result<ClipboardItem> {
        let image_entries = ImageFormat::iter()
            .map(|format| (self.image_format_atom(format), format))
            .collect::<Vec<_>>();

        let text_format_atoms: &[Atom] = &[
            self.inner.atoms.UTF8_STRING,
            self.inner.atoms.UTF8_MIME_0,
            self.inner.atoms.UTF8_MIME_1,
            self.inner.atoms.STRING,
            self.inner.atoms.TEXT,
            self.inner.atoms.TEXT_MIME_UNKNOWN,
        ];

        // image formats first, as they are more specific, and read will return the first
        // format that the contents can be converted to
        let mut format_atoms = Vec::with_capacity(image_entries.len() + text_format_atoms.len());
        format_atoms.extend(image_entries.iter().map(|(atom, _)| *atom));
        format_atoms.extend_from_slice(text_format_atoms);

        let result = self.inner.read(&format_atoms, selection)?;

        log::trace!(
            "read clipboard as format {:?}",
            self.inner.atom_name(result.format)
        );

        for (format_atom, image_format) in image_entries {
            if result.format == format_atom {
                let bytes = result.bytes;
                let id = hash(&bytes);
                return Ok(ClipboardItem::new_image(&Image {
                    id,
                    format: image_format,
                    bytes,
                }));
            }
        }

        let text = if result.format == self.inner.atoms.STRING {
            // ISO Latin-1
            // See: https://stackoverflow.com/questions/28169745/what-are-the-options-to-convert-iso-8859-1-latin-1-to-a-string-utf-8
            result.bytes.into_iter().map(|c| c as char).collect()
        } else {
            String::from_utf8(result.bytes).map_err(|_| Error::ConversionFailure)?
        };
        Ok(ClipboardItem::new_string(text))
    }

    pub fn is_owner(&self, selection: ClipboardKind) -> bool {
        self.inner.is_owner(selection).unwrap_or(false)
    }

    /// Oxyde: the clipboard, to be read on another thread.
    pub(crate) fn source(&self) -> Box<dyn gpui::ClipboardSource> {
        Box::new(X11Source(Arc::clone(&self.inner)))
    }

    /// Oxyde: runs `on_change` each time the types the clipboard is offered as are
    /// known anew, from now on.
    pub(crate) fn watch(&self, on_change: Box<dyn Fn() + Send>) {
        *self.inner.watcher.lock() = Some(on_change);
        match self.inner.watch_owner() {
            Ok(()) => self.inner.owner_changed(),
            Err(error) => log::warn!("The clipboard's changes are not told: {error}"),
        }
    }

    /// Oxyde: the types the clipboard is offered as, from memory.
    pub(crate) fn types(&self) -> Option<Vec<String>> {
        self.inner.offered.lock().types.clone()
    }

    /// Oxyde: whether another application's clipboard offers `mime_type`, from memory.
    pub(crate) fn offers(&self, mime_type: &str) -> bool {
        let offered = self.inner.offered.lock();
        !offered.own
            && offered
                .types
                .iter()
                .flatten()
                .any(|offered| offered == mime_type)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // We start with locking the global guard to prevent race
        // conditions below.
        let mut global_cb = CLIPBOARD.lock();
        // Oxyde: the handles are counted, not the references: a source or a reading thread
        // holds one too.
        if self.inner.handles.fetch_sub(1, Ordering::Relaxed) == 1 {
            // If this was the last handle, then we should destroy the global object,
            // and send the data to the clipboard manager.
            //
            // The handover waits for the clipboard manager, so it runs on its own thread rather
            // than blocking this one, which can be the UI thread switching display modes. A
            // clipboard created meanwhile is independent of this one.
            let Some(global_cb) = global_cb.take() else {
                return;
            };
            let inner = Arc::clone(&self.inner);
            match std::thread::Builder::new()
                .name("Clipboard handover".to_owned())
                .spawn(move || shut_down(inner, global_cb))
            {
                Ok(handover) => HANDOVERS.lock().push(handover),
                Err(error) => {
                    log::error!(
                        "Failed to hand the clipboard over to the clipboard manager: {error}"
                    )
                }
            }
        }
    }
}

/// Threads handing a dropped clipboard's data to the clipboard manager.
static HANDOVERS: Mutex<Vec<JoinHandle<()>>> = parking_lot::const_mutex(Vec::new());

/// Waits for dropped clipboards to finish handing their data to the clipboard manager.
///
/// Called before the process exits, which would otherwise lose data still being handed over.
pub(crate) fn wait_for_clipboard_handovers() {
    let handovers = std::mem::take(&mut *HANDOVERS.lock());
    for handover in handovers {
        if handover.join().is_err() {
            log::error!("The clipboard handover thread panicked.");
        }
    }
}

/// Hands the clipboard's data to the clipboard manager, then stops serving it.
fn shut_down(inner: Arc<Inner>, global_cb: GlobalClipboard) {
    if let Err(e) = inner.ask_clipboard_manager_to_request_our_data() {
        log::error!(
            "Could not hand the clipboard data over to the clipboard manager: {}",
            e
        );
    }
    if let Err(e) = inner.server.conn.destroy_window(inner.server.win_id) {
        log::error!("Failed to destroy the clipboard window. Error: {}", e);
        return;
    }
    if let Err(e) = inner.server.conn.flush() {
        log::error!("Failed to flush the clipboard window. Error: {}", e);
        return;
    }
    if let Err(e) = global_cb.server_handle.join() {
        // Let's try extracting the error message
        let message;
        if let Some(msg) = e.downcast_ref::<&'static str>() {
            message = Some((*msg).to_string());
        } else if let Some(msg) = e.downcast_ref::<String>() {
            message = Some(msg.clone());
        } else {
            message = None;
        }
        if let Some(message) = message {
            log::error!(
                "The clipboard server thread panicked. Panic message: '{}'",
                message,
            );
        } else {
            log::error!("The clipboard server thread panicked.");
        }
    }
}

fn into_unknown<E: std::fmt::Display>(error: E) -> Error {
    Error::Unknown {
        description: error.to_string(),
    }
}

/// Clipboard selection
///
/// Linux has a concept of clipboard "selections" which tend to be used in different contexts. This
/// enum provides a way to get/set to a specific clipboard
///
/// See <https://specifications.freedesktop.org/clipboards-spec/clipboards-0.1.txt> for a better
/// description of the different clipboards.
#[derive(Copy, Clone, Debug)]
pub enum ClipboardKind {
    /// Typically used selection for explicit cut/copy/paste actions (ie. windows/macos like
    /// clipboard behavior)
    Clipboard,

    /// Typically used for mouse selections and/or currently selected text. Accessible via middle
    /// mouse click.
    Primary,

    /// The secondary clipboard is rarely used but theoretically available on X11.
    Secondary,
}

/// Configuration on how long to wait for a new X11 copy event is emitted.
#[derive(Default)]
pub(crate) enum WaitConfig {
    /// Waits until the given [`Instant`] has reached.
    #[allow(
        unused,
        reason = "Right now we don't wait for clipboard contents to sync on app close, but we may in the future"
    )]
    Until(Instant),

    /// Waits forever until a new event is reached.
    #[allow(
        unused,
        reason = "Right now we don't wait for clipboard contents to sync on app close, but we may in the future"
    )]
    Forever,

    /// It shouldn't wait.
    #[default]
    None,
}

#[non_exhaustive]
pub enum Error {
    /// The clipboard contents were not available in the requested format.
    /// This could either be due to the clipboard being empty or the clipboard contents having
    /// an incompatible format to the requested one (eg when calling `get_image` on text)
    ContentNotAvailable,

    /// The native clipboard is not accessible due to being held by an other party.
    ///
    /// This "other party" could be a different process or it could be within
    /// the same program. So for example you may get this error when trying
    /// to interact with the clipboard from multiple threads at once.
    ///
    /// Note that it's OK to have multiple `Clipboard` instances. The underlying
    /// implementation will make sure that the native clipboard is only
    /// opened for transferring data and then closed as soon as possible.
    ClipboardOccupied,

    /// The image or the text that was about the be transferred to/from the clipboard could not be
    /// converted to the appropriate format.
    ConversionFailure,

    /// Oxyde: the data passed the limit of a bounded read.
    TooLarge,

    /// Oxyde: the owner stopped answering during a bounded read.
    TimedOut,

    /// Any error that doesn't fit the other error types.
    ///
    /// The `description` field is only meant to help the developer and should not be relied on as a
    /// means to identify an error case during runtime.
    Unknown { description: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
			Error::ContentNotAvailable => f.write_str("The clipboard contents were not available in the requested format or the clipboard is empty."),
			Error::ClipboardOccupied => f.write_str("The native clipboard is not accessible due to being held by an other party."),
			Error::ConversionFailure => f.write_str("The image or the text that was about the be transferred to/from the clipboard could not be converted to the appropriate format."),
			Error::TooLarge => f.write_str("The clipboard contents are too large."),
			Error::TimedOut => f.write_str("The clipboard owner did not answer in time."),
			Error::Unknown { description } => f.write_fmt(format_args!("Unknown error while interacting with the clipboard: {description}")),
		}
    }
}

impl std::error::Error for Error {}

impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Error::*;
        macro_rules! kind_to_str {
			($( $e: pat ),*) => {
				match self {
					$(
						$e => stringify!($e),
					)*
				}
			}
		}
        let name = kind_to_str!(
            ContentNotAvailable,
            ClipboardOccupied,
            ConversionFailure,
            TooLarge,
            TimedOut,
            Unknown { .. }
        );
        f.write_fmt(format_args!("{name} - \"{self}\""))
    }
}

impl Error {
    pub(crate) fn unknown<M: Into<String>>(message: M) -> Self {
        Error::Unknown {
            description: message.into(),
        }
    }
}

/// Oxyde: against a real X server, with an owner of its own. Without `DISPLAY` they pass
/// having tried nothing.
#[cfg(test)]
mod oxyde_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// The clipboard is the process's, and its owner the display's: one test at a time.
    static ONE_AT_A_TIME: Mutex<()> = parking_lot::const_mutex(());

    #[derive(Clone, Copy, PartialEq)]
    enum Manner {
        Answers,
        /// Never says anything.
        Frozen,
        /// Announces 4 GiB for its image, then sends nothing.
        Boasts,
    }

    /// Takes the clipboard as another application, offering an image. Returns how many
    /// times it was asked for its types.
    fn owner(display: &str, manner: Manner) -> Arc<AtomicUsize> {
        let context = XContext::new(display).unwrap();
        let atom = |name: &str| {
            let conn = &context.conn;
            conn.intern_atom(false, name.as_bytes())
                .unwrap()
                .reply()
                .unwrap()
                .atom
        };
        let (clipboard, targets, incr, png) = (
            atom("CLIPBOARD"),
            atom("TARGETS"),
            atom("INCR"),
            atom("image/png"),
        );
        context
            .conn
            .set_selection_owner(context.win_id, clipboard, Time::CURRENT_TIME)
            .unwrap();
        context.conn.flush().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        std::thread::spawn(move || {
            while let Ok(event) = context.conn.wait_for_event() {
                let Event::SelectionRequest(event) = event else {
                    continue;
                };
                if event.target == targets {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
                if manner == Manner::Frozen {
                    continue;
                }
                let (kind, value) = if event.target == targets {
                    (u32::from(AtomEnum::ATOM), vec![targets, png])
                } else {
                    (incr, vec![u32::MAX])
                };
                let conn = &context.conn;
                conn.change_property32(
                    PropMode::REPLACE,
                    event.requestor,
                    event.property,
                    kind,
                    &value,
                )
                .unwrap();
                conn.send_event(
                    false,
                    event.requestor,
                    EventMask::NO_EVENT,
                    SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: event.sequence,
                        time: event.time,
                        requestor: event.requestor,
                        selection: event.selection,
                        target: event.target,
                        property: event.property,
                    },
                )
                .unwrap();
                conn.flush().unwrap();
            }
        });
        asked
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !what() {
            assert!(Instant::now() < end, "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn settle(seconds: u64) {
        std::thread::sleep(Duration::from_secs(seconds));
    }

    #[test]
    fn the_types_are_asked_once_for_each_change_of_owner() {
        let Ok(display) = std::env::var("DISPLAY") else {
            return;
        };
        let _turn = ONE_AT_A_TIME.lock();
        let clipboard = Clipboard::new(&display).unwrap();
        let (changed, changes) = std::sync::mpsc::channel();
        clipboard.watch(Box::new(move || {
            let _ = changed.send(());
        }));
        let offered = Some(vec!["TARGETS".to_owned(), "image/png".to_owned()]);

        let first = owner(&display, Manner::Answers);
        until(|| clipboard.types() == offered);
        assert!(clipboard.offers("image/png"));
        settle(2);
        assert_eq!(first.load(Ordering::SeqCst), 1);
        assert!(changes.try_iter().count() > 0);
        settle(1);
        assert_eq!(changes.try_iter().count(), 0);

        let second = owner(&display, Manner::Answers);
        until(|| second.load(Ordering::SeqCst) == 1);
        until(|| clipboard.types() == offered);

        // Its own contents are told without asking, and are not another's.
        clipboard
            .set_text("x".into(), ClipboardKind::Clipboard, WaitConfig::None)
            .unwrap();
        let own = Some(vec!["UTF8_STRING".to_owned()]);
        assert_eq!(clipboard.types(), own);
        settle(1);
        assert_eq!(clipboard.types(), own);
        assert!(!clipboard.offers("UTF8_STRING"));
    }

    #[test]
    fn a_frozen_owner_is_asked_once_and_leaves_the_types_unknown() {
        let Ok(display) = std::env::var("DISPLAY") else {
            return;
        };
        let _turn = ONE_AT_A_TIME.lock();
        let clipboard = Clipboard::new(&display).unwrap();
        clipboard.watch(Box::new(|| {}));
        // Whoever held the clipboard until now has been asked.
        settle(1);

        let asked = owner(&display, Manner::Frozen);
        settle(6);

        assert_eq!(clipboard.types(), None);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_size_announced_past_the_limit_is_refused_at_once() {
        let Ok(display) = std::env::var("DISPLAY") else {
            return;
        };
        let _turn = ONE_AT_A_TIME.lock();
        let clipboard = Clipboard::new(&display).unwrap();
        owner(&display, Manner::Boasts);
        let started = Instant::now();

        let error = clipboard
            .source()
            .read("image/png", 1 << 20)
            .expect_err("too large");

        assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn the_last_handle_hands_over_while_a_source_is_alive() {
        let Ok(display) = std::env::var("DISPLAY") else {
            return;
        };
        let _turn = ONE_AT_A_TIME.lock();
        let clipboard = Clipboard::new(&display).unwrap();
        let other = Clipboard::new(&display).unwrap();
        let _source = clipboard.source();

        drop(other);
        assert!(CLIPBOARD.lock().is_some());
        drop(clipboard);
        assert!(CLIPBOARD.lock().is_none());
        wait_for_clipboard_handovers();
    }
}
