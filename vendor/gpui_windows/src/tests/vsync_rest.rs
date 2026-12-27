use super::{FRAME_LINGER, LINGER, REST, VSyncRest, VSyncWake};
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

/// Runs a turn while `signal` comes from another thread, early in its rest.
fn turn_during(
    rest: &mut VSyncRest,
    any_presentable: bool,
    signal: impl FnOnce() + Send,
) -> Duration {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(REST / 5);
            signal();
        });
        turn(rest, any_presentable)
    })
}

#[test]
fn without_a_signal_the_thread_rests() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    for any_presentable in [true, false, true] {
        assert!(turn(&mut rest, any_presentable) >= REST);
    }
}

#[test]
fn a_wake_ends_the_rest_and_restores_the_full_rate() {
    for any_presentable in [true, false] {
        let wake = VSyncWake::new();
        let mut rest = at_rest(&wake);
        assert!(turn_during(&mut rest, any_presentable, || wake.wake()) < REST);
        assert!(rest.full_rate_until > Instant::now() + LINGER / 2);
        assert!(turn(&mut rest, any_presentable) < REST / 2);
    }
}

#[test]
fn a_requested_frame_ends_the_rest_for_a_moment() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    assert!(turn_during(&mut rest, true, || wake.request_frame()) < REST);
    assert!(turn(&mut rest, true) < REST / 2);
    assert!(rest.full_rate_until <= Instant::now() + FRAME_LINGER);
    std::thread::sleep(FRAME_LINGER);
    assert!(turn(&mut rest, true) >= REST);
}

#[test]
fn a_requested_frame_waits_for_a_presentable_window() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    assert!(turn_during(&mut rest, false, || wake.request_frame()) >= REST);
    wake.request_frame();
    assert!(turn(&mut rest, false) >= REST);
}

#[test]
fn a_requested_frame_does_not_shorten_the_full_rate() {
    let wake = VSyncWake::new();
    let mut rest = at_rest(&wake);
    wake.wake();
    turn(&mut rest, true);
    let until = rest.full_rate_until;
    wake.request_frame();
    turn(&mut rest, true);
    assert_eq!(rest.full_rate_until, until);
}

#[test]
fn a_signal_sent_before_the_rest_is_not_lost() {
    for signal in [VSyncWake::wake, VSyncWake::request_frame] {
        let wake = VSyncWake::new();
        let mut rest = at_rest(&wake);
        signal(&wake);
        assert!(turn(&mut rest, true) < REST / 2);
        assert!(rest.full_rate_until > Instant::now());
    }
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
