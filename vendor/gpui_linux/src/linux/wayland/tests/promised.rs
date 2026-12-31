//! A receiver that only read the other types gets its files; one that asks for them that way
//! has nothing written.
use super::*;
use calloop::EventLoop;
use std::{
    io::{PipeReader, Read},
    time::Instant,
};

const OTHER: &str = "application/x-other";

type Kept = Rc<RefCell<Option<PromisedDrop>>>;

struct Drag {
    event_loop: EventLoop<'static, ()>,
    promised: Promised,
    writes: Rc<Cell<u32>>,
    asked_another_way: Rc<Cell<bool>>,
}

impl Drag {
    fn new() -> Self {
        let event_loop = EventLoop::try_new().unwrap();
        let (writes, asked_another_way) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        let (count, asked) = (writes.clone(), asked_another_way.clone());
        let promise = FilePromise::new(move |receiver| {
            count.set(count.get() + 1);
            receiver.deliver(vec![PathBuf::from("/staging/note.txt")]);
        })
        .offering(&[OTHER], |_| Some(b"service".to_vec()))
        .taken_when(move || asked.get());
        let promised = Promised::new(event_loop.handle(), promise);
        Self {
            event_loop,
            promised,
            writes,
            asked_another_way,
        }
    }

    /// Files that take time: the drop to answer comes with the state it tells.
    fn slow(promise: impl FnOnce(FilePromise) -> FilePromise) -> (Self, Kept) {
        let (drag, kept) = (Self::new(), Kept::default());
        let receiver = kept.clone();
        drag.promised.0.borrow_mut().promise = promise(FilePromise::new(move |drop| {
            *receiver.borrow_mut() = Some(drop)
        }));
        (drag, kept)
    }

    fn state(&self) -> PromisedState {
        self.promised.0.borrow().state.get()
    }

    fn request(&self, kind: &str) -> PipeReader {
        let (reader, writer) = std::io::pipe().unwrap();
        // SAFETY: the descriptor is open, and only its flags change.
        unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        self.promised.request(kind, writer.into());
        reader
    }

    fn run(&mut self, milliseconds: u64) {
        let until = Instant::now() + Duration::from_millis(milliseconds);
        while Instant::now() < until {
            self.event_loop
                .dispatch(Duration::from_millis(20), &mut ())
                .unwrap();
        }
    }
}

/// What was written to the pipe, and whether it was closed.
fn read(reader: &mut PipeReader) -> (String, bool) {
    let mut bytes = Vec::new();
    let closed = reader.read_to_end(&mut bytes).is_ok();
    (String::from_utf8(bytes).unwrap(), closed)
}

/// Plasma's desktop reads every type while hovering; the drop then goes elsewhere.
#[test]
fn a_receiver_after_another_read_the_other_types_gets_the_files() {
    let mut drag = Drag::new();
    let mut hovered = drag.request(OTHER);
    drag.run(50);
    assert_eq!(read(&mut hovered), ("service".into(), true));
    drag.promised.dropped();
    let mut list = drag.request(FILE_LIST_MIME_TYPE);
    drag.run(2000);
    assert_eq!(drag.writes.get(), 1);
    let (list, closed) = read(&mut list);
    assert!(list.ends_with("file:///staging/note.txt\r\n"), "{list:?}");
    assert!(closed);
}

#[test]
fn a_receiver_that_asks_for_the_files_another_way_has_nothing_written() {
    let mut drag = Drag::new();
    drag.request(OTHER);
    drag.promised.dropped();
    let mut list = drag.request(FILE_LIST_MIME_TYPE);
    drag.run(100);
    drag.asked_another_way.set(true);
    drag.run(1500);
    assert_eq!(drag.writes.get(), 0);
    let (list, closed) = read(&mut list);
    assert!(!list.contains("file:"), "{list:?}");
    assert!(closed, "a reader is left waiting");
}

/// Dolphin reads the list while hovering, and the other types only once dropped on.
#[test]
fn a_receiver_that_reads_the_other_types_at_the_drop_has_nothing_written() {
    let mut drag = Drag::new();
    drag.request(FILE_LIST_MIME_TYPE);
    drag.run(50);
    drag.promised.dropped();
    drag.run(20);
    drag.request(OTHER);
    drag.asked_another_way.set(true);
    drag.run(2000);
    assert_eq!(drag.writes.get(), 0);
}

/// Plasma's desktop ends the drag without waiting for the answer to its request.
#[test]
fn a_drag_ended_before_the_request_arrives_is_not_taken_as_abandoned() {
    let mut drag = Drag::new();
    drag.request(OTHER);
    drag.promised.dropped();
    drag.promised.abandon();
    drag.run(200);
    drag.asked_another_way.set(true);
    drag.run(1500);
    assert_eq!(drag.writes.get(), 0);
}

/// Stands for the portal, whose key names what it was given.
fn portal(files: Vec<PathBuf>, mut pipe: File) {
    write!(pipe, "key of {}", files[0].display()).unwrap();
}

/// A sandboxed receiver reads the key at the drop, with nothing before it: it is no list.
#[test]
fn the_key_of_a_transfer_comes_alone_once_the_files_are_written() {
    let mut drag = Drag::new();
    drag.promised.0.borrow_mut().transfer = portal;
    let mut hovered = drag.request(FILE_TRANSFER_MIME_TYPE);
    drag.run(50);
    assert_eq!(drag.writes.get(), 0, "written before the drop");
    drag.promised.dropped();
    let mut key = drag.request(FILE_TRANSFER_MIME_TYPE);
    drag.run(600);
    assert_eq!(drag.writes.get(), 1);
    let expected = ("key of /staging/note.txt".to_string(), true);
    assert_eq!(read(&mut hovered), expected);
    assert_eq!(read(&mut key), expected);
    // Written already, the files are given at once.
    let mut again = drag.request(FILE_TRANSFER_MIME_TYPE);
    assert_eq!(read(&mut again), expected);
    assert_eq!(drag.writes.get(), 1);
}

/// Firefox and KDE give up on one type before they ask for the other: the files go on being
/// written meanwhile, and are only abandoned once nothing asks again.
#[test]
fn a_receiver_that_goes_from_one_type_to_the_other_does_not_abandon_the_files() {
    let (mut drag, kept) = Drag::slow(|promise| promise);
    drag.promised.dropped();
    let key = drag.request(FILE_TRANSFER_MIME_TYPE);
    drag.run(50);
    drop(key);
    drag.run(350);
    let mut list = drag.request(FILE_LIST_MIME_TYPE);
    drag.run(700);
    assert_eq!(drag.state(), PromisedState::Waiting);
    kept.take().unwrap().deliver(vec![PathBuf::from("/staging/note.txt")]);
    drag.run(50);
    let (list, closed) = read(&mut list);
    assert!(list.ends_with("file:///staging/note.txt\r\n"), "{list:?}");
    assert!(closed);
}

#[test]
fn files_that_nothing_asks_for_any_more_are_abandoned() {
    let (mut drag, _kept) = Drag::slow(|promise| promise);
    drag.promised.dropped();
    drop(drag.request(FILE_TRANSFER_MIME_TYPE));
    drag.run(1000);
    assert_eq!(drag.state(), PromisedState::Abandoned);
}

/// Firefox asks for the list as the drag enters it, waits for a second and never asks again.
#[test]
fn files_quickly_written_are_given_to_an_application_only_hovered() {
    let (mut drag, kept) = Drag::slow(FilePromise::written_on_hover);
    drag.promised.0.borrow_mut().transfer = portal;
    let mut list = drag.request(FILE_LIST_MIME_TYPE);
    assert_eq!(drag.state(), PromisedState::Hovered);
    kept.take()
        .unwrap()
        .deliver(vec![PathBuf::from("/staging/note.txt")]);
    drag.run(50);
    let expected = ("file:///staging/note.txt\r\n".to_string(), true);
    assert_eq!(read(&mut list), expected);
    // Dropped, it asks for them through the portal: they are not written again.
    drag.promised.dropped();
    assert_eq!(drag.state(), PromisedState::Waiting);
    let mut key = drag.request(FILE_TRANSFER_MIME_TYPE);
    assert_eq!(read(&mut key).0, "key of /staging/note.txt");
    drag.promised.abandon();
    drag.run(1200);
    assert_eq!(drag.state(), PromisedState::Waiting);
    assert!(kept.take().is_none());
}

#[test]
fn files_written_on_hover_are_told_as_not_dropped_or_as_taken_another_way() {
    let (drag, kept) = Drag::slow(FilePromise::written_on_hover);
    drag.request(FILE_LIST_MIME_TYPE);
    drag.promised.abandon();
    assert_eq!(drag.state(), PromisedState::Cancelled);
    drop(kept);

    let asked = Rc::new(Cell::new(false));
    let taken = asked.clone();
    let (mut drag, kept) =
        Drag::slow(|promise| promise.written_on_hover().taken_when(move || taken.get()));
    drag.request(FILE_LIST_MIME_TYPE);
    kept.take()
        .unwrap()
        .deliver(vec![PathBuf::from("/staging/note.txt")]);
    drag.promised.dropped();
    drag.run(500);
    asked.set(true);
    drag.run(700);
    assert_eq!(drag.state(), PromisedState::Taken);
}
