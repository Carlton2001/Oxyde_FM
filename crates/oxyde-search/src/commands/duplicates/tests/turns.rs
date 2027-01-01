use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn a_disk_that_pays_for_seeks_reads_one_file_at_a_time_whatever_its_volume() {
    let turns = Turns::with(|path| path.starts_with("ssd"), |_| 1);
    let volumes = [turns.of(Path::new("c")), turns.of(Path::new("d"))];
    let (reading, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for reader in 0..8 {
            let (volume, reading, most) = (&volumes[reader % 2], &reading, &most);
            scope.spawn(move || {
                for _ in 0..10 {
                    volume.read(|| {
                        let count = reading.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(count, Ordering::SeqCst);
                        std::thread::yield_now();
                        reading.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            });
        }
    });
    assert_eq!(most.into_inner(), 1);
    assert!(turns.of(Path::new("ssd")).0.is_none());
}

#[test]
fn disks_do_not_wait_for_each_other() {
    let turns = Turns::with(|_| false, |path| path.as_os_str().len() as u64);
    let (one, other) = (turns.of(Path::new("a")), turns.of(Path::new("bb")));
    assert_eq!(one.read(|| other.read(|| 5)), 5);
}

#[test]
fn files_of_a_slow_disk_are_read_by_one_thread_in_the_order_of_their_paths() {
    let turns = Turns::with(|path| path.starts_with("ssd"), |_| 1);
    let items = ["b/2", "ssd/1", "a/9", "b/1", "a/1", "ssd/2"]
        .map(|path| (turns.of(Path::new(path)), PathBuf::from(path)));
    let read = Mutex::new(Vec::new());
    let mut results = read_all(
        items,
        |(turn, _)| Some(turn),
        |(_, path)| path.clone(),
        |(_, path)| {
            if !path.starts_with("ssd") {
                let mut read = read.lock().unwrap();
                read.push((thread::current().id(), path.clone()));
            }
            (path != Path::new("a/9")).then_some(path)
        },
    );
    results.sort();
    let kept = ["a/1", "b/1", "b/2", "ssd/1", "ssd/2"].map(PathBuf::from);
    assert_eq!(results, kept);
    let (threads, paths): (Vec<_>, Vec<_>) = read.into_inner().unwrap().into_iter().unzip();
    assert_eq!(paths, ["a/1", "a/9", "b/1", "b/2"].map(PathBuf::from));
    assert!(threads.iter().all(|thread| *thread == threads[0]));
}

#[test]
fn a_disk_that_does_not_answer_holds_up_no_other_one() {
    // The disk of each path is its length.
    let turns = Turns::with(
        |path| path.starts_with("ssd"),
        |path| path.as_os_str().len() as u64,
    );
    let stalled = turns.of(Path::new("a"));
    let items: Vec<(Turn, &str)> = (0..300)
        .map(|item| ["a", "bb", "ssd"][item % 3])
        .map(|disk| (turns.of(Path::new(disk)), disk))
        .collect();
    let (answered, answers) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        let reader = stalled.read(|| {
            let reader = scope.spawn(move || {
                read_all(
                    items,
                    |(turn, _)| Some(turn),
                    |(_, disk)| PathBuf::from(disk),
                    |(turn, disk)| turn.read(|| answered.send(disk).ok()),
                )
            });
            for _ in 0..200 {
                let wait = std::time::Duration::from_secs(10);
                assert_ne!(answers.recv_timeout(wait).unwrap(), "a");
            }
            assert!(!reader.is_finished());
            reader
        });
        assert_eq!(reader.join().unwrap().len(), 300);
    });
}
