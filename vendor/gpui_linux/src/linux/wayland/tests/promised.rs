//! A receiver that only read the other types gets its files; one that asks for them that way
//! has nothing written.
use super::*;
use calloop::EventLoop;
use std::{
    io::{PipeReader, Read},
    time::Instant,
};

const OTHER: &str = "application/x-other";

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
