use super::{LINGER, REST, VSyncRest, VSyncWake};
use std::time::{Duration, Instant};

/// A thread whose full rate has just run out.
fn at_rest(wake: &VSyncWake) -> VSyncRest<'_> {
    let mut rest = VSyncRest::new(wake);
    rest.full_rate_until = Instant::now();
    rest
}

fn turn(rest: &mut VSyncRest, any_presentable: bool) -> Duration {
    let start = Instant::now();
    rest.end_turn(any_presentable);
    start.elapsed()
}

#[test]
fn a_presentable_window_keeps_the_full_rate() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    assert!(turn(&mut rest, true) < REST / 2);
    // Hidden just after, it does not slow the thread down at once.
    assert!(turn(&mut rest, false) < REST / 2);
    assert!(rest.full_rate_until > Instant::now());
}

#[test]
fn without_a_presentable_window_the_thread_rests() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    assert!(turn(&mut rest, false) >= REST);
    assert!(turn(&mut rest, false) >= REST);
}

#[test]
fn a_wake_ends_the_rest_and_restores_the_full_rate() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(REST / 5);
            wake.wake();
        });
        assert!(turn(&mut rest, false) < REST);
    });
    assert!(rest.full_rate_until > Instant::now() + LINGER / 2);
    assert!(turn(&mut rest, false) < REST / 2);
}

#[test]
fn a_wake_sent_before_the_rest_is_not_lost() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    wake.wake();
    assert!(turn(&mut rest, false) < REST / 2);
    assert!(rest.full_rate_until > Instant::now());
}

#[test]
fn a_wake_reaches_every_thread() {
    let wake = VSyncWake::new();
    let mut previous = at_rest(&wake);
    let mut current = at_rest(&wake);
    wake.wake();
    assert!(turn(&mut previous, false) < REST / 2);
    assert!(turn(&mut current, false) < REST / 2);
}
