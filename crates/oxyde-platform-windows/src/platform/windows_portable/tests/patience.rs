use super::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

#[test]
fn what_follows_a_piece_kept_too_long_is_read_and_lost() {
    let lost = AtomicU32::new(0);
    let run = |kept: [u64; 3], left: u32| {
        lost.store(0, Ordering::Release);
        let lose = || {
            std::thread::sleep(Duration::from_millis(20));
            lost.fetch_add(1, Ordering::AcqRel) + 1 < left
        };
        let patience = Some(Duration::from_millis(200));
        let late = watched(patience, lose, |watch| {
            kept.map(|time| {
                let keep = || std::thread::sleep(Duration::from_millis(time));
                let ((), late) = watch.during(keep);
                // Waiting for the device is not keeping it waiting, and nothing is lost then.
                let before = lost.load(Ordering::Acquire);
                std::thread::sleep(Duration::from_millis(60));
                assert_eq!(lost.load(Ordering::Acquire), before);
                late
            })
        });
        (late, lost.load(Ordering::Acquire))
    };
    assert_eq!(run([60, 60, 60], 1000), ([false; 3], 0));
    let (late, lost) = run([0, 600, 0], 1000);
    assert_eq!(late, [false, true, false]);
    assert!((2..=25).contains(&lost), "{lost}");
    // The end of the file comes first.
    assert_eq!(run([0, 600, 0], 3), ([false, true, false], 3));
}

#[test]
fn a_transfer_that_ends_or_panics_is_not_waited_for() {
    let started = Instant::now();
    watched(None, || panic!("nothing was kept"), |_| ());
    let fails = || watched(None, || true, |kept| kept.during(|| panic!("the receiver")));
    let failed = std::panic::catch_unwind(fails);
    assert!(failed.is_err());
    assert!(started.elapsed() < PATIENCE / 2);
}

#[test]
fn an_answer_to_another_request_is_told_apart() {
    let mut storages = 1u32.to_le_bytes().to_vec();
    storages.extend(0x0001_0001u32.to_le_bytes());
    // Version 1.00 of the protocol, then the vendor and so on.
    let mut device = vec![100, 0, 6, 0, 0, 0, 100, 0];
    device.resize(323, 0);
    assert!(answers(STORAGES, &storages));
    assert!(answers(STORAGES, &0u32.to_le_bytes()));
    assert!(answers(DEVICE_INFO, &device));
    assert!(!answers(STORAGES, &device));
    assert!(!answers(DEVICE_INFO, &storages));
    for operation in [STORAGES, DEVICE_INFO] {
        assert!(!answers(operation, &[]));
        assert!(!answers(operation, &[7, 0]));
    }
}
