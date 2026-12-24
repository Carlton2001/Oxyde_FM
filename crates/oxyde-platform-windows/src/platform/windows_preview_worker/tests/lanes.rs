use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn requests_share_the_first_free_sessions_and_never_exceed_them() {
    let lanes = Lanes::new();
    let first = lanes.take(3, &|| Ok(())).unwrap();
    let second = lanes.take(3, &|| Ok(())).unwrap();
    assert_eq!((first.index, second.index), (0, 1));
    drop(first);
    assert_eq!(lanes.take(3, &|| Ok(())).unwrap().index, 0);
    drop(second);

    let running = [const { AtomicUsize::new(0) }; 3];
    let served = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..50 {
                    let lane = lanes.take(3, &|| Ok(())).unwrap();
                    assert_eq!(running[lane.index].fetch_add(1, Ordering::SeqCst), 0);
                    std::thread::yield_now();
                    running[lane.index].fetch_sub(1, Ordering::SeqCst);
                    served.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert_eq!(served.into_inner(), 400);
}

#[test]
fn a_request_waiting_for_a_session_stops_with_oxyde() {
    let lanes = Lanes::new();
    let _busy = lanes.take(1, &|| Ok(())).unwrap();
    let calls = AtomicUsize::new(0);
    let error = lanes
        .take(1, &|| {
            if calls.fetch_add(1, Ordering::SeqCst) == 2 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        })
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}
