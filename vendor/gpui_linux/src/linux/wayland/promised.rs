//! Oxyde: the receivers of a drag of files that do not exist yet. Writing starts once the
//! files are dropped and a receiver waits for their list: what it asked for waits until they
//! are written. Files quickly written are as soon as an application hovered asks: Firefox asks
//! then only, for a second. One that asks after the drop is kept waiting with lines of a URI
//! list that hold nothing, as Qt gives up on a silent source. The key of a transfer through
//! the portal has no such line: a receiver that gives up on it may still ask for the list. One
//! that takes the files another way, through another offered type, gets nothing written. Having
//! read such a type is no proof, as Plasma reads them all while hovering, and Dolphin reads
//! them after the drop only: when such a way is offered, writing waits a moment for it.
use super::{
    clipboard::FILE_LIST_MIME_TYPE,
    file_transfer::{self, FILE_TRANSFER_MIME_TYPE},
};
use calloop::{
    LoopHandle, PostAction,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use gpui::{FileDragPaths, FilePromise, PromisedDrop, PromisedState};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, OwnedFd},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

/// Qt gives up after a second without a byte.
const KEEP_ALIVE: Duration = Duration::from_millis(300);
const NOTHING: &[u8] = b"\r\n";
/// How long after the drop a receiver has to read the other types: Dolphin does at once.
const AT_THE_DROP: Duration = Duration::from_millis(300);
/// How long a receiver that read another type has to ask for the files that way: Plasma
/// does not wait for the answer before it ends the drag.
const ANOTHER_WAY: Duration = Duration::from_secs(1);

/// Every clone is the same drag.
#[derive(Clone)]
pub(crate) struct Promised(Rc<RefCell<Receivers>>);

/// A pipe waiting for the files.
struct Waiting {
    pipe: File,
    /// Asked for the key of a transfer, not for the list.
    transfer: bool,
    /// A receiver that asked before the drop gives up on a silent source in its own time.
    after_drop: bool,
}

struct Receivers {
    loop_handle: LoopHandle<'static, ()>,
    promise: FilePromise,
    waiting: Vec<Waiting>,
    /// Known once written; empty when there is nothing to give.
    files: Option<Vec<PathBuf>>,
    /// Gives files to the portal, and the key of their transfer to a receiver.
    transfer: fn(Vec<PathBuf>, File),
    state: Rc<Cell<PromisedState>>,
    dropped: bool,
    written: bool,
    /// Another type than the list was read, by one receiver or another.
    read_another: bool,
    /// Writing waits for a receiver that may take the files another way.
    deferred: bool,
    /// None was waiting at the last look, while the files are written.
    unread: bool,
}

impl Receivers {
    /// Whether the files are taken another way, which closes the pipes left waiting.
    fn taken(&mut self) -> bool {
        if !self.promise.taken() {
            return false;
        }
        self.state.set(PromisedState::Taken);
        self.waiting.clear();
        true
    }

    /// Answers `receiver` with `files`, which were written.
    fn give(&self, receiver: Waiting, files: &[PathBuf]) {
        if receiver.transfer {
            if !files.is_empty() {
                (self.transfer)(files.to_vec(), receiver.pipe);
            }
            return;
        }
        let entries = files.iter().map(|path| (path.clone(), false));
        let list = super::client::file_uri_list(&FileDragPaths::new(entries));
        send(&self.loop_handle, receiver.pipe, list.into_bytes());
    }
}

impl Promised {
    pub fn new(loop_handle: LoopHandle<'static, ()>, promise: FilePromise) -> Self {
        Self(Rc::new(RefCell::new(Receivers {
            loop_handle,
            promise,
            waiting: Vec::new(),
            files: None,
            transfer: file_transfer::send,
            state: Rc::default(),
            dropped: false,
            written: false,
            read_another: false,
            deferred: false,
            unread: false,
        })))
    }

    /// Whether receivers may only copy.
    pub fn copies_only(&self) -> bool {
        self.0.borrow().promise.copies_only()
    }

    /// Whether the files are offered through the file transfer portal too.
    pub fn transfers(&self) -> bool {
        !self.0.borrow().promise.is_by_path_only()
    }

    /// The types offered besides the URI list and the key of a transfer.
    pub fn types(&self) -> &'static [&'static str] {
        self.0.borrow().promise.types()
    }

    /// A receiver asks for `kind` through `fd`.
    pub fn request(&self, kind: &str, fd: OwnedFd) {
        // A receiver that reads nothing must not stop the interface.
        // SAFETY: `fd` is open, and these calls only change its flags.
        unsafe {
            let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
            if flags >= 0 {
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        let pipe = File::from(fd);
        let mut receivers = self.0.borrow_mut();
        let transfer = kind == FILE_TRANSFER_MIME_TYPE;
        if !transfer && kind != FILE_LIST_MIME_TYPE {
            let promise = receivers.promise.clone();
            drop(receivers);
            if let Some(bytes) = promise.answer(kind) {
                let mut receivers = self.0.borrow_mut();
                receivers.read_another = true;
                send(&receivers.loop_handle, pipe, bytes);
            }
            return;
        }
        if receivers.taken() {
            return;
        }
        let after_drop = receivers.dropped;
        let receiver = Waiting {
            pipe,
            transfer,
            after_drop,
        };
        if let Some(files) = &receivers.files {
            receivers.give(receiver, files);
            return;
        }
        receivers.waiting.push(receiver);
        let on_hover = receivers.promise.is_written_on_hover();
        drop(receivers);
        if after_drop {
            self.write_soon();
        } else if on_hover {
            self.write();
        }
    }

    /// The files were dropped on another application.
    pub fn dropped(&self) {
        let waiting = {
            let mut receivers = self.0.borrow_mut();
            receivers.dropped = true;
            if receivers.state.get() == PromisedState::Hovered {
                receivers.state.set(PromisedState::Waiting);
            }
            receivers.waiting.retain(|receiver| !closed(&receiver.pipe));
            let this = self.clone();
            let kept = receivers.loop_handle.insert_source(
                Timer::from_duration(KEEP_ALIVE),
                move |_, _, _| {
                    if this.keep_alive() {
                        TimeoutAction::ToDuration(KEEP_ALIVE)
                    } else {
                        TimeoutAction::Drop
                    }
                },
            );
            if let Err(error) = kept {
                log::warn!("A drag's receiver may give up waiting: {error}");
            }
            !receivers.waiting.is_empty()
        };
        if waiting {
            self.write_soon();
        }
        // Tells that files written already are taken another way.
        self.later(ANOTHER_WAY, |this| {
            this.0.borrow_mut().taken();
        });
    }

    /// The receiver is done with the drag: what is not written yet need not be.
    pub fn abandon(&self) {
        let read_another = {
            let mut receivers = self.0.borrow_mut();
            receivers.waiting.clear();
            if !receivers.dropped {
                receivers.state.set(PromisedState::Cancelled);
                return;
            }
            receivers.read_another
        };
        // It may be done because it asked for the files another way, which is still coming.
        if read_another {
            self.later(ANOTHER_WAY, Self::give_up);
        } else {
            self.give_up();
        }
    }

    /// Nothing waits for the files any more.
    fn give_up(&self) {
        let gave_up = {
            let mut receivers = self.0.borrow_mut();
            let gave_up = !receivers.taken()
                && receivers.dropped
                && receivers.files.is_none()
                && receivers.state.get() == PromisedState::Waiting;
            if gave_up {
                receivers.state.set(PromisedState::Abandoned);
            }
            gave_up
        };
        // Told as a receiver that gives up while its files are written.
        if gave_up {
            self.write();
        }
    }

    /// Has the files written for the receivers waiting, once none of them can be about to
    /// take them another way.
    fn write_soon(&self) {
        {
            let mut receivers = self.0.borrow_mut();
            if receivers.written || receivers.promise.types().is_empty() {
                drop(receivers);
                return self.write();
            }
            if std::mem::replace(&mut receivers.deferred, true) {
                return;
            }
        }
        self.later(AT_THE_DROP, |this| {
            if this.0.borrow().read_another {
                this.later(ANOTHER_WAY, Self::write_waited);
            } else {
                this.write_waited();
            }
        });
    }

    /// The end of the wait of [`Self::write_soon`].
    fn write_waited(&self) {
        let waited = {
            let mut receivers = self.0.borrow_mut();
            receivers.deferred = false;
            !receivers.waiting.is_empty()
        };
        if waited {
            self.write();
        }
    }

    /// Runs `then` after `delay`, or at once without a timer.
    fn later(&self, delay: Duration, then: fn(&Self)) {
        let this = self.clone();
        let loop_handle = self.0.borrow().loop_handle.clone();
        let timer = Timer::from_duration(delay);
        let kept = loop_handle.insert_source(timer, move |_, _, _| {
            then(&this);
            TimeoutAction::Drop
        });
        if let Err(error) = kept {
            log::warn!("Cannot wait for a drag's receiver: {error}");
            then(self);
        }
    }

    /// Has the files written, once.
    fn write(&self) {
        let (promise, state) = {
            let mut receivers = self.0.borrow_mut();
            if receivers.written || receivers.taken() {
                return;
            }
            receivers.written = true;
            if !receivers.dropped {
                receivers.state.set(PromisedState::Hovered);
            }
            (receivers.promise.clone(), receivers.state.clone())
        };
        let this = self.clone();
        promise.write(PromisedDrop::new(state, move |paths| this.answer(paths)));
    }

    /// Whether to go on.
    fn keep_alive(&self) -> bool {
        let mut receivers = self.0.borrow_mut();
        if receivers.taken()
            || receivers.files.is_some()
            || receivers.state.get() != PromisedState::Waiting
        {
            return false;
        }
        receivers.waiting.retain_mut(|receiver| {
            if receiver.transfer || !receiver.after_drop {
                return !closed(&receiver.pipe);
            }
            match receiver.pipe.write(NOTHING) {
                Ok(_) => true,
                Err(error) => error.kind() == ErrorKind::WouldBlock,
            }
        });
        // All those that asked closed their end while the files were written, and none came
        // back for another type: Firefox and KDE give up on one before they ask for the next.
        let unread = receivers.written && receivers.waiting.is_empty();
        if unread && receivers.unread {
            receivers.state.set(PromisedState::Abandoned);
        }
        receivers.unread = unread;
        true
    }

    fn answer(&self, paths: Option<Vec<PathBuf>>) {
        let files = paths.unwrap_or_default();
        let mut receivers = self.0.borrow_mut();
        for receiver in std::mem::take(&mut receivers.waiting) {
            receivers.give(receiver, &files);
        }
        receivers.files = Some(files);
    }
}

/// Whether the other end of `pipe` was closed. Writes nothing.
fn closed(pipe: &File) -> bool {
    let mut poll = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // SAFETY: one descriptor, open, and no wait.
    unsafe { libc::poll(&mut poll, 1, 0) > 0 && poll.revents & libc::POLLERR != 0 }
}

/// Writes `bytes` as the receiver reads them, then closes `pipe`.
fn send(loop_handle: &LoopHandle<'static, ()>, pipe: File, bytes: Vec<u8>) {
    if bytes.is_empty() {
        return;
    }
    let mut written = 0;
    let sent = loop_handle.insert_source(
        Generic::new(pipe, calloop::Interest::WRITE, calloop::Mode::Level),
        move |_, pipe, _| {
            // SAFETY: the file is not dropped while borrowed here.
            let pipe = unsafe { pipe.get_mut() };
            loop {
                match pipe.write(&bytes[written..]) {
                    Ok(count) if written + count == bytes.len() => break Ok(PostAction::Remove),
                    Ok(count) => written += count,
                    Err(error) if error.kind() == ErrorKind::WouldBlock => {
                        break Ok(PostAction::Continue);
                    }
                    Err(_) => break Ok(PostAction::Remove),
                }
            }
        },
    );
    if let Err(error) = sent {
        log::warn!("Cannot answer a drag's receiver: {error}");
    }
}

#[cfg(test)]
#[path = "tests/promised.rs"]
mod tests;
