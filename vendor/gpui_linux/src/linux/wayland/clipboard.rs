use std::{
    fs::File,
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
    sync::Arc,
};

use calloop::{LoopHandle, PostAction};
use filedescriptor::Pipe;
use strum::IntoEnumIterator;
use wayland_client::{Connection, Proxy, backend::ObjectId, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::platform::{
    CLIPBOARD_IDLE_TIMEOUT, CLIPBOARD_TOTAL_TIMEOUT, PIPE_READ_TIMEOUT, read_fd_bounded,
    read_fd_with_timeout,
};
use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat, hash};

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

// Oxyde: files, offered beside their paths as text in the formats file managers read:
// URIs for KDE and GTK 4, GNOME's list with its copy or cut verb, KDE's cut mark.
pub(crate) const FILE_MIME_TYPES: [&str; 3] =
    ["text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection"];
/// Oxyde: the metadata of an item's text entry that marks its files as cut.
pub(crate) const CUT_METADATA: &str = "cut";

/// Oxyde: the files of an item and whether they are cut.
fn files(item: &ClipboardItem) -> Option<(&[std::path::PathBuf], bool)> {
    let paths = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => Some(paths.paths()),
        _ => None,
    })?;
    let cut = item.entries().iter().any(|entry| {
        matches!(entry, ClipboardEntry::String(text) if text.metadata.as_deref() == Some(CUT_METADATA))
    });
    Some((paths, cut))
}

/// Oxyde: the image of an item.
fn image(item: &ClipboardItem) -> Option<&Image> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(image),
        _ => None,
    })
}

/// Oxyde: what an item is offered as.
pub(crate) fn offered(item: &ClipboardItem) -> Vec<&'static str> {
    if let Some(image) = image(item) {
        return vec![image.format.mime_type()];
    }
    let mut types = TEXT_MIME_TYPES.to_vec();
    if files(item).is_some() {
        types.extend(FILE_MIME_TYPES);
    }
    types
}

/// Oxyde: a `file://` URI, bytes outside the unreserved set escaped.
fn file_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Oxyde: the bytes of an item for `mime_type`.
pub(crate) fn bytes_for(item: &ClipboardItem, mime_type: &str) -> Option<Vec<u8>> {
    if let Some(image) = image(item) {
        return (image.format.mime_type() == mime_type).then(|| image.bytes.clone());
    }
    let uris = |separator: &str| {
        files(item).map(|(paths, _)| paths.iter().map(|path| file_uri(path)).collect::<Vec<_>>().join(separator))
    };
    let cut = || files(item).map(|(_, cut)| cut);
    match mime_type {
        "text/uri-list" => uris("\r\n").map(|uris| format!("{uris}\r\n").into_bytes()),
        "x-special/gnome-copied-files" => {
            let verb = if cut()? { "cut" } else { "copy" };
            uris("\n").map(|uris| format!("{verb}\n{uris}").into_bytes())
        }
        "application/x-kde-cutselection" => cut().map(|cut| if cut { b"1".to_vec() } else { b"0".to_vec() }),
        _ => item.text().map(String::into_bytes),
    }
}

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    self_mime: String,

    // Internal clipboard
    /// Oxyde: shared with the sources, so an image is never copied for them.
    contents: Option<Arc<ClipboardItem>>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        let pipe = Pipe::new().unwrap();
        self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().unwrap();

        match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        // Normalize the text to unix line endings, otherwise
        // copying from eg: firefox inserts a lot of blank
        // lines, and that is super annoying.
        let result = text_content.replace("\r\n", "\n");
        Some(ClipboardItem::new_string(result))
    }

    fn read_image(&self, connection: &Connection) -> Option<ClipboardItem> {
        for format in ImageFormat::iter() {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type) {
                let id = hash(&bytes);
                return Some(ClipboardItem {
                    entries: vec![ClipboardEntry::Image(Image { format, bytes, id })],
                });
            }
        }
        None
    }
}

/// Oxyde: a selection as it was offered. Its owner fills a pipe, read with a deadline.
struct WaylandSource {
    offer: WlDataOffer,
    connection: Connection,
    types: Vec<String>,
    /// What this application put there, answered from memory.
    own: Option<Arc<ClipboardItem>>,
}

impl gpui::ClipboardSource for WaylandSource {
    fn owned(&self) -> bool {
        self.own.is_some()
    }

    fn types(&self) -> std::io::Result<Vec<String>> {
        Ok(match &self.own {
            Some(item) => offered(item).into_iter().map(String::from).collect(),
            None => self.types.clone(),
        })
    }

    fn read(&self, mime_type: &str, limit: usize) -> std::io::Result<Vec<u8>> {
        use std::io::{Error, ErrorKind};
        if let Some(item) = &self.own {
            let bytes = bytes_for(item, mime_type).ok_or(ErrorKind::NotFound)?;
            if bytes.len() > limit {
                return Err(ErrorKind::FileTooLarge.into());
            }
            return Ok(bytes);
        }
        let pipe = Pipe::new().map_err(|error| Error::other(error.to_string()))?;
        // SAFETY: the descriptor stays open for the duration of the request, which
        // duplicates it.
        let write = unsafe { BorrowedFd::borrow_raw(pipe.write.as_raw_fd()) };
        self.offer.receive(mime_type.to_string(), write);
        self.connection.flush().map_err(Error::other)?;
        drop(pipe.write);
        read_fd_bounded(
            pipe.read,
            CLIPBOARD_IDLE_TIMEOUT,
            CLIPBOARD_TOTAL_TIMEOUT,
            limit,
        )
    }
}

impl Clipboard {
    pub fn new(connection: Connection, loop_handle: LoopHandle<'static, ()>) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) {
        self.contents = Some(Arc::new(item));
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    /// Oxyde: which offer is the selection's.
    pub fn offer_id(&self) -> Option<ObjectId> {
        self.current_offer.as_ref().map(|offer| offer.inner.id())
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    pub fn send(&self, mime_type: String, fd: OwnedFd) {
        // Oxyde: files in the type asked for.
        if let Some(bytes) = self.contents.as_ref().and_then(|contents| bytes_for(contents, &mime_type)) {
            self.send_bytes(fd, bytes);
        }
    }

    pub fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    /// Oxyde: the types of the selection, from memory: what the item holds when this
    /// application filled it, else what its owner announced.
    pub fn types(&self) -> Vec<String> {
        let Some(offer) = self.current_offer.as_ref() else {
            return Vec::new();
        };
        match &self.contents {
            Some(item) if offer.has_mime_type(&self.self_mime) => {
                offered(item).into_iter().map(String::from).collect()
            }
            _ => offer.mime_types.clone(),
        }
    }

    /// Oxyde: whether another client's selection offers `mime_type`, from the types it
    /// announced, without reading it.
    pub fn offers(&self, mime_type: &str) -> bool {
        self.current_offer.as_ref().is_some_and(|offer| {
            offer.has_mime_type(mime_type) && !offer.has_mime_type(&self.self_mime)
        })
    }

    /// Oxyde: the current selection, read on another thread.
    pub fn source(&self) -> Option<Box<dyn gpui::ClipboardSource>> {
        let offer = self.current_offer.as_ref()?;
        let own = offer.has_mime_type(&self.self_mime);
        Some(Box::new(WaylandSource {
            offer: offer.inner.clone(),
            connection: self.connection.clone(),
            types: offer.mime_types.clone(),
            own: own.then(|| self.contents.clone()).flatten(),
        }))
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_offer.as_ref()?;
        if let Some(cached) = self.cached_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.as_deref().cloned();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_read = Some(item.clone());
        Some(item)
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        let mut written = 0;
        self.loop_handle
            .insert_source(
                calloop::generic::Generic::new(
                    File::from(fd),
                    calloop::Interest::WRITE,
                    calloop::Mode::Level,
                ),
                move |_, file, _| {
                    let file = unsafe { file.get_mut() };
                    loop {
                        match file.write(&bytes[written..]) {
                            Ok(n) if written + n == bytes.len() => {
                                written += n;
                                break Ok(PostAction::Remove);
                            }
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                                break Ok(PostAction::Continue);
                            }
                            Err(_) => break Ok(PostAction::Remove),
                        }
                    }
                },
            )
            .unwrap();
    }
}

#[cfg(test)]
mod oxyde_tests {
    use super::*;

    #[test]
    fn files_are_offered_in_the_formats_of_file_managers() {
        let item = ClipboardItem {
            entries: vec![
                ClipboardEntry::String(gpui::ClipboardString { text: "/tmp/Été a\n/tmp/b".into(), metadata: Some(CUT_METADATA.into()) }),
                ClipboardEntry::ExternalPaths(gpui::ExternalPaths(["/tmp/Été a", "/tmp/b"].iter().map(Into::into).collect())),
            ],
        };
        assert_eq!(offered(&item).len(), 6);
        let text = |mime| String::from_utf8(bytes_for(&item, mime).unwrap()).unwrap();
        assert_eq!(text("text/uri-list"), "file:///tmp/%C3%89t%C3%A9%20a\r\nfile:///tmp/b\r\n");
        assert_eq!(text("x-special/gnome-copied-files"), "cut\nfile:///tmp/%C3%89t%C3%A9%20a\nfile:///tmp/b");
        assert_eq!(text("application/x-kde-cutselection"), "1");
        assert_eq!(text("text/plain"), "/tmp/Été a\n/tmp/b");
        assert_eq!(offered(&ClipboardItem::new_string("text".into())).len(), 3);
    }

    #[test]
    fn an_image_is_offered_in_its_format_alone() {
        let item = ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]));
        assert_eq!(offered(&item), ["image/png"]);
        assert_eq!(bytes_for(&item, "image/png"), Some(vec![1, 2, 3]));
        assert_eq!(bytes_for(&item, "text/plain"), None);
    }
}
