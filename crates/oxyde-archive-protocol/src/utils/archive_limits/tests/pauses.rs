use super::*;
use std::thread::sleep;

const LIMIT: Duration = Duration::from_millis(400);
const PAUSE: Duration = Duration::from_millis(600);

fn paused_budget() -> (ArchiveBudget, PauseClock) {
    let pauses = PauseClock::default();
    let limits = ArchiveLimits {
        max_duration: LIMIT,
        ..ArchiveLimits::EXTRACTION
    };
    (ArchiveBudget::with_pauses(limits, pauses.clone()), pauses)
}

fn pause(pauses: &PauseClock) {
    pauses.pause();
    sleep(PAUSE);
    pauses.resume();
}

#[test]
fn a_pause_outside_any_checkpoint_does_not_consume_the_deadline() {
    let (budget, pauses) = paused_budget();
    pauses.pause();
    sleep(PAUSE);
    // Another thread still computes: the pause going on is already left out.
    budget.check_time().unwrap();
    pauses.resume();
    budget.check_time().unwrap();
    // Working time still counts.
    sleep(LIMIT);
    let error = budget.check_time().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn a_pause_inside_a_checkpoint_is_left_out_only_once() {
    let (budget, pauses) = paused_budget();
    budget
        .checkpoint(&|| {
            pause(&pauses);
            Ok(())
        })
        .unwrap();
    sleep(LIMIT);
    let error = budget.check_time().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn a_renewed_budget_ignores_earlier_pauses_and_leaves_out_later_ones() {
    let (budget, pauses) = paused_budget();
    pause(&pauses);
    let second = budget.renewed();
    pause(&pauses);
    second.check_time().unwrap();
    sleep(LIMIT);
    let error = second.check_time().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}
