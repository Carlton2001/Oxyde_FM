use super::*;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

const NEVER: &dyn Fn() -> bool = &|| false;

#[test]
fn waiting_for_a_turn_can_be_cancelled_without_releasing_it() {
    let turns = Turns::new();
    let held = turns.take(true, NEVER).unwrap();
    let cancelled = AtomicBool::new(false);
    let (ready_tx, ready_rx) = mpsc::channel();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            ready_tx.send(()).unwrap();
            let refused = turns
                .take(false, &|| cancelled.load(Ordering::Relaxed))
                .is_none();
            (refused, Instant::now())
        });
        ready_rx.recv().unwrap();
        thread::sleep(Duration::from_millis(20));
        let started = Instant::now();
        cancelled.store(true, Ordering::Relaxed);
        let (refused, ended) = waiting.join().unwrap();
        assert!(refused);
        assert!(ended.duration_since(started) < Duration::from_secs(1));
    });
    assert_eq!(turns.readers().count, 1);
    drop(held);
    assert_eq!(turns.readers().count, 0);
}

#[test]
fn a_disk_takes_one_reader_alone_or_a_bounded_number_together() {
    let turns = Turns::new();
    // Refused at once: the second check of the cancellation ends the wait.
    let try_take = |alone| {
        let asked = std::cell::Cell::new(false);
        turns.take(alone, &|| asked.replace(true))
    };
    let alone = try_take(true).unwrap();
    assert!(try_take(true).is_none());
    assert!(try_take(false).is_none());
    drop(alone);
    let several: Vec<_> = (0..MAX_READERS).map(|_| try_take(false).unwrap()).collect();
    assert!(try_take(false).is_none());
    assert!(try_take(true).is_none());
    drop(several);
    assert!(try_take(true).is_some());
}

#[test]
fn a_reader_that_panics_gives_its_turn_back() {
    let turns = Turns::new();
    let panicked = thread::scope(|scope| {
        scope
            .spawn(|| {
                let _turn = turns.take(true, NEVER);
                panic!("reader");
            })
            .join()
    });
    assert!(panicked.is_err());
    assert!(turns.take(true, NEVER).is_some());
}

#[test]
fn files_of_one_folder_and_of_the_next_get_their_own_disk() {
    let root = tempfile::tempdir().unwrap();
    let disks = Disks::new();
    for name in ["a.txt", "b.txt", "nested/c.txt", "a.txt"] {
        let path = root.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
        assert_eq!(disks.disk_of_file(&path), get_physical_disk_id(&path));
        let last = disks.folder.lock().unwrap().clone();
        assert_eq!(last.unwrap().0, path.parent().unwrap());
    }
}
