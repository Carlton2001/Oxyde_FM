use super::*;
use std::sync::mpsc;

const SOON: Duration = Duration::from_secs(10);

fn key(name: &str) -> Key {
    Key::for_device(
        name,
        1,
        1,
        crate::preview_disk::Detail::Grid,
        "cache".as_ref(),
    )
}

fn pixels() -> Pixels {
    Pixels {
        bgra: image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255])),
        animated: false,
        limited: false,
    }
}

/// A writer that says what starts to be written, then waits to be let through.
fn held(entries: usize) -> (Arc<Writer>, mpsc::Receiver<String>, mpsc::Sender<()>) {
    let (started, starts) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Mutex::new(released);
    let writer = Writer::start(entries, 1024, move |key, _| {
        let _ = started.send(key.source.to_string_lossy().into_owned());
        let _ = released.lock().unwrap().recv();
    });
    (Arc::new(writer.unwrap()), starts, release)
}

#[test]
fn a_thumbnail_is_handed_over_and_read_back_while_the_disk_is_busy() {
    let (writer, starts, release) = held(4);
    let generation = writer.generation().unwrap();
    assert!(writer.enqueue(generation, key("a"), pixels()));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "a");
    assert!(writer.enqueue(generation, key("b"), pixels()));
    for name in ["a", "b"] {
        let kept = writer.pending(&key(name).file).unwrap();
        assert_eq!(kept.bgra, pixels().bgra);
    }
    assert!(writer.pending(&key("c").file).is_none());
    release.send(()).unwrap();
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "b");
    assert!(writer.pending(&key("a").file).is_none());
}

#[test]
fn past_a_full_queue_a_thumbnail_is_written_by_the_thread_that_made_it() {
    let (writer, starts, release) = held(1);
    let generation = writer.generation().unwrap();
    assert!(writer.enqueue(generation, key("a"), pixels()));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "a");
    assert!(writer.enqueue(generation, key("b"), pixels()));
    let (done, writing) = mpsc::channel();
    let other = writer.clone();
    std::thread::spawn(move || done.send(other.enqueue(generation, key("c"), pixels())));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "c");
    assert!(writer.pending(&key("c").file).is_some());
    assert!(writing.recv_timeout(Duration::from_millis(50)).is_err());
    for _ in 0..3 {
        release.send(()).unwrap();
    }
    assert!(writing.recv_timeout(SOON).unwrap());
    assert!(writer.close(SOON));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "b");
}

#[test]
fn clearing_forgets_what_waits_and_refuses_what_was_made_before() {
    let (writer, starts, release) = held(1);
    let generation = writer.generation().unwrap();
    assert!(writer.enqueue(generation, key("a"), pixels()));
    starts.recv_timeout(SOON).unwrap();
    assert!(writer.enqueue(generation, key("b"), pixels()));
    let other = writer.clone();
    std::thread::spawn(move || other.enqueue(generation, key("c"), pixels()));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "c");
    let (cleared, clearing) = mpsc::channel();
    let other = writer.clone();
    std::thread::spawn(move || cleared.send(other.pause()));
    while writer.generation().is_some() {
        std::thread::yield_now();
    }
    // The clear waits for both writes in progress.
    release.send(()).unwrap();
    assert!(clearing.recv_timeout(Duration::from_millis(50)).is_err());
    release.send(()).unwrap();
    let pause = clearing.recv_timeout(SOON).unwrap();
    assert!(writer.generation().is_none());
    drop(pause);
    assert!(!writer.enqueue(generation, key("d"), pixels()));
    let generation = writer.generation().unwrap();
    assert!(writer.enqueue(generation, key("e"), pixels()));
    assert_eq!(starts.recv_timeout(SOON).unwrap(), "e");
    release.send(()).unwrap();
}

#[test]
fn closing_writes_what_is_left_but_does_not_wait_for_ever() {
    let (writer, starts, release) = held(4);
    let generation = writer.generation().unwrap();
    for name in ["a", "b"] {
        assert!(writer.enqueue(generation, key(name), pixels()));
    }
    release.send(()).unwrap();
    release.send(()).unwrap();
    assert!(writer.close(SOON));
    assert_eq!(starts.try_iter().collect::<Vec<_>>(), ["a", "b"]);
    assert!(!writer.enqueue(generation, key("c"), pixels()));

    let (writer, starts, _release) = held(4);
    let generation = writer.generation().unwrap();
    assert!(writer.enqueue(generation, key("a"), pixels()));
    starts.recv_timeout(SOON).unwrap();
    assert!(!writer.close(Duration::from_millis(20)));
}

#[test]
fn an_entry_that_panics_does_not_stop_the_next_ones() {
    let (written, writes) = mpsc::channel();
    let writer = Writer::start(4, 1024, move |key, _| {
        assert_ne!(key.source, Path::new("bad"));
        let _ = written.send(());
    })
    .unwrap();
    let generation = writer.generation().unwrap();
    for name in ["bad", "good"] {
        assert!(writer.enqueue(generation, key(name), pixels()));
    }
    writes.recv_timeout(SOON).unwrap();
}
