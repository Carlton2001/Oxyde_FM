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
