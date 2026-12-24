use super::*;
use std::sync::Arc;

#[test]
fn an_idle_worker_keeps_watching_until_the_work_ends() {
    let idle = IdleWorkers::default();
    assert!(!idle.wait());
    idle.end();
    assert!(idle.wait());
}

#[test]
fn the_end_wakes_every_idle_worker() {
    let idle = Arc::new(IdleWorkers::default());
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let idle = idle.clone();
            std::thread::spawn(move || while !idle.wait() {})
        })
        .collect();
    idle.end();
    for worker in workers {
        worker.join().unwrap();
    }
}
