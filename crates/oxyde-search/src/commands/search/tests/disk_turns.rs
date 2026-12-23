use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Instant,
};

const NEVER: &dyn Fn() -> bool = &|| false;

/// A read of an internal solid-state disk, or of a disk read by one at a time.
fn text(number: u64, several: bool) -> Request {
    Request {
        disk: Disk { number, several },
        office: false,
    }
}

fn office(number: u64, several: bool) -> Request {
    Request {
        office: true,
        ..text(number, several)
    }
}

impl Admission {
    /// Queues a request without waiting for it.
    fn ask(&self, request: Request) -> u64 {
        let mut state = self.state();
        let number = state.next;
        state.next += 1;
        state.waiting.push_back((number, request));
        state.grant();
        number
    }

    /// The turn of a request, if it was granted.
    fn granted(&self, number: u64, request: Request) -> Option<Turn<'_>> {
        let mut state = self.state();
        let index = state
            .granted
            .iter()
            .position(|&granted| granted == number)?;
        state.granted.swap_remove(index);
        Some(Turn(self, request))
    }

    fn try_take(&self, request: Request) -> Option<Turn<'_>> {
        // Refused at once: the second check of the cancellation ends the wait.
        let asked = std::cell::Cell::new(false);
        self.take(request, &|| asked.replace(true))
    }

    fn is_idle(&self) -> bool {
        let state = self.state();
        state.disks.is_empty()
            && !state.office
            && state.waiting.is_empty()
            && state.granted.is_empty()
    }
}

#[test]
fn waiting_for_a_turn_can_be_cancelled_without_releasing_it() {
    let admission = Admission::new();
    let held = admission.take(text(1, false), NEVER).unwrap();
    let cancelled = AtomicBool::new(false);
    thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let turn = admission.take(text(1, true), &|| cancelled.load(Ordering::Relaxed));
            (turn.is_none(), Instant::now())
        });
        while admission.state().waiting.is_empty() {
            thread::yield_now();
        }
        let started = Instant::now();
        cancelled.store(true, Ordering::Relaxed);
        let (refused, ended) = waiting.join().unwrap();
        assert!(refused);
        assert!(ended.duration_since(started) < Duration::from_secs(1));
    });
    assert_eq!(admission.state().disks[&1].count, 1);
    drop(held);
    assert!(admission.is_idle());
}

#[test]
fn a_disk_takes_one_reader_alone_or_a_bounded_number_together() {
    let admission = Admission::new();
    let alone = admission.try_take(text(1, false)).unwrap();
    assert!(admission.try_take(text(1, false)).is_none());
    assert!(admission.try_take(text(1, true)).is_none());
    // Another disk does not wait.
    assert!(admission.try_take(text(2, false)).is_some());
    drop(alone);
    let several: Vec<_> = (0..MAX_READERS)
        .map(|_| admission.try_take(text(1, true)).unwrap())
        .collect();
    assert!(admission.try_take(text(1, true)).is_none());
    assert!(admission.try_take(text(1, false)).is_none());
    drop(several);
    assert!(admission.try_take(text(1, false)).is_some());
    assert!(admission.is_idle());
}

#[test]
fn a_reader_that_panics_gives_its_turn_back() {
    let admission = Admission::new();
    let panicked = thread::scope(|scope| {
        scope
            .spawn(|| {
                let _turn = admission.take(office(1, false), NEVER);
                panic!("reader");
            })
            .join()
    });
    assert!(panicked.is_err());
    assert!(admission.is_idle());
}

#[test]
fn a_reader_alone_is_not_overtaken_by_later_shared_readers() {
    let admission = Admission::new();
    let first = admission.try_take(text(1, true)).unwrap();
    let alone = admission.ask(text(1, false));
    // Turns are free, but the next one belongs to the reader already waiting.
    let later = admission.ask(text(1, true));
    assert!(admission.granted(later, text(1, true)).is_none());
    drop(first);
    let alone = admission.granted(alone, text(1, false)).unwrap();
    assert!(admission.granted(later, text(1, true)).is_none());
    drop(alone);
    assert!(admission.granted(later, text(1, true)).is_some());
    assert!(admission.is_idle());
}

#[test]
fn a_document_waiting_for_its_disk_leaves_the_permit_to_the_other_disks() {
    let admission = Admission::new();
    let stalled = admission.try_take(text(1, false)).unwrap();
    let waiting = admission.ask(office(1, false));
    // Both an idle disk and an internal one, one document after the other.
    drop(admission.try_take(office(2, false)).unwrap());
    let other = admission.try_take(office(3, true)).unwrap();
    assert!(admission.try_take(office(2, false)).is_none());
    drop(stalled);
    // Its disk is ready: it waits for the permit alone, before any later document.
    assert!(admission.granted(waiting, office(1, false)).is_none());
    let later = admission.ask(office(2, false));
    drop(other);
    let turn = admission.granted(waiting, office(1, false)).unwrap();
    assert!(admission.granted(later, office(2, false)).is_none());
    drop(turn);
    assert!(admission.granted(later, office(2, false)).is_some());
    assert!(admission.is_idle());
}

#[test]
fn the_oldest_document_keeps_a_turn_of_its_disk_and_the_next_ones_none() {
    let admission = Admission::new();
    let permit = admission.try_take(office(2, false)).unwrap();
    let oldest = admission.ask(office(1, true));
    let next = admission.ask(office(1, true));
    let texts: Vec<_> = (1..MAX_READERS)
        .map(|_| admission.try_take(text(1, true)).unwrap())
        .collect();
    // The last turn is the document's, even though the permit is taken.
    assert!(admission.try_take(text(1, true)).is_none());
    drop(permit);
    let oldest = admission.granted(oldest, office(1, true)).unwrap();
    assert!(admission.granted(next, office(1, true)).is_none());
    drop(texts);
    assert!(admission.granted(next, office(1, true)).is_none());
    drop(oldest);
    assert!(admission.granted(next, office(1, true)).is_some());
    assert!(admission.is_idle());
}

#[test]
fn a_document_that_only_waits_for_the_permit_does_not_hold_back_its_disk() {
    let admission = Admission::new();
    let permit = admission.try_take(office(1, false)).unwrap();
    let oldest = admission.ask(office(2, true));
    let next = admission.ask(office(3, false));
    drop(admission.try_take(text(3, false)).unwrap());
    drop(permit);
    drop(admission.granted(oldest, office(2, true)).unwrap());
    assert!(admission.granted(next, office(3, false)).is_some());
    assert!(admission.is_idle());
}

#[test]
fn a_cancelled_request_gives_up_what_it_reserved() {
    let admission = Admission::new();
    let first = admission.try_take(text(1, true)).unwrap();
    let cancelled = AtomicBool::new(false);
    thread::scope(|scope| {
        let alone = scope.spawn({
            let (admission, cancelled) = (&admission, &cancelled);
            move || {
                let request = text(1, false);
                let turn = admission.take(request, &|| cancelled.load(Ordering::Relaxed));
                turn.is_none()
            }
        });
        while admission.state().waiting.is_empty() {
            thread::yield_now();
        }
        let later = admission.ask(text(1, true));
        cancelled.store(true, Ordering::Relaxed);
        assert!(alone.join().unwrap());
        assert!(admission.granted(later, text(1, true)).is_some());
    });
    drop(first);
    assert!(admission.is_idle());
}

#[test]
fn many_threads_on_several_disks_all_finish_within_the_limits() {
    let admission = Admission::new();
    let documents = std::sync::atomic::AtomicUsize::new(0);
    thread::scope(|scope| {
        for reader in 0..24u64 {
            let (admission, documents) = (&admission, &documents);
            scope.spawn(move || {
                for step in 0..200 {
                    let mix = reader * 31 + step * 7;
                    let disk = mix % 3;
                    // Disk 0 is shared by some and read alone by others.
                    let several = disk == 2 || (disk == 0 && mix % 5 != 0);
                    let request = if mix % 4 == 0 {
                        office(disk, several)
                    } else {
                        text(disk, several)
                    };
                    let turn = admission.take(request, NEVER).unwrap();
                    if request.office {
                        assert_eq!(documents.fetch_add(1, Ordering::SeqCst), 0);
                    }
                    {
                        let state = admission.state();
                        let readers = &state.disks[&disk];
                        assert!(readers.count <= if several { MAX_READERS } else { 1 });
                        assert_eq!(readers.alone, !several);
                    }
                    if request.office {
                        documents.fetch_sub(1, Ordering::SeqCst);
                    }
                    drop(turn);
                }
            });
        }
    });
    assert!(admission.is_idle());
}

#[test]
fn files_of_one_folder_and_of_the_next_get_their_own_disk() {
    let root = Path::new("root");
    // One disk per folder, named by it.
    let disks = Disks::with(
        root,
        |path| path.parent().unwrap().as_os_str().len() as u64,
        |_| true,
    );
    for name in ["a.txt", "b.txt", "nested/c.txt", "a.txt"] {
        let path = root.join(name);
        let disk = disks.disk_of_file(&path);
        assert_eq!(disk, disks.disk_of_target(&path));
        assert!(disk.several);
        let last = disks.folder.lock().unwrap().clone();
        assert_eq!(last.unwrap(), (path.parent().unwrap().into(), disk));
    }
    let unknown = Disks::with(root, |_| 0, |_| true);
    assert!(!unknown.reads_several());
}

#[test]
fn volumes_sharing_a_disk_number_are_judged_apart() {
    // A volume on the first disk alone, and one spanning it and a hard disk.
    let root = Path::new("root");
    let disks = Disks::with(root, |_| 7, |path| !path.starts_with("root/spanned"));
    assert!(disks.reads_several());
    let turn = |path: &str| {
        let disk = disks.disk_of_file(&root.join(path));
        (disk.number, disk.several)
    };
    assert_eq!(turn("a.txt"), (7, true));
    assert_eq!(turn("spanned/b.txt"), (7, false));
    assert_eq!(turn("c.txt"), (7, true));
    assert!(
        !disks
            .disk_of_target(Path::new("root/spanned/d.txt"))
            .several
    );
}

#[test]
fn a_document_behind_a_stalled_one_keeps_the_next_turn_of_its_disk() {
    let admission = Admission::new();
    // The oldest document waits for a disk that never answers.
    let stalled = admission.try_take(text(1, false)).unwrap();
    let oldest = admission.ask(office(1, false));
    // The next one is ready, but the permit is taken by a document of another disk.
    let permit = admission.try_take(office(3, false)).unwrap();
    let next = admission.ask(office(2, false));
    // Texts of its disk cannot overtake it: it is ready when the permit comes back.
    assert!(admission.try_take(text(2, false)).is_none());
    let later = admission.ask(office(3, false));
    drop(permit);
    let turn = admission.granted(next, office(2, false)).unwrap();
    assert!(admission.granted(later, office(3, false)).is_none());
    drop(turn);
    drop(admission.granted(later, office(3, false)).unwrap());
    drop(stalled);
    assert!(admission.granted(oldest, office(1, false)).is_some());
    assert!(admission.is_idle());
}
