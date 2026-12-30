use super::*;

const ANSWERS: [&str; 5] = ["enter", "space", "escape", "a", "f4"];

fn question(operation: &str, by_itself: bool) -> Option<(Question, bool)> {
    let question = Question {
        operation: operation.into(),
        number: 1,
    };
    Some((question, by_itself))
}

fn after(start: Instant, milliseconds: u64) -> Instant {
    start + Duration::from_millis(milliseconds)
}

#[test]
fn a_question_that_opens_by_itself_waits_for_the_typing_to_end() {
    let start = Instant::now();
    for key in ANSWERS {
        let mut shown = Shown::default();
        shown.show(question("a", true), start);
        assert!(shown.ignores(key, false, after(start, 10)), "{key}");
        // Each key ignored starts the wait again.
        assert!(shown.ignores(key, false, after(start, 505)), "{key}");
        assert!(shown.ignores_keys(after(start, 1004)));
        assert!(!shown.ignores_keys(after(start, 1005)));
        assert!(!shown.ignores(key, false, after(start, 1005)), "{key}");
    }
}

#[test]
fn moving_between_the_buttons_is_heard_at_once() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.show(question("a", true), start);
    for key in ["tab", "up", "down", "left", "right"] {
        assert!(!shown.ignores(key, false, after(start, 400)), "{key}");
        assert!(!shown.ignores(key, true, after(start, 400)), "{key}");
    }
    assert!(!shown.ignores("enter", false, after(start, 500)));
}

#[test]
fn a_question_asked_for_hears_the_keyboard_at_once() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.show(question("a", false), start);
    assert!(!shown.ignores("enter", false, start));
    // Brought back while it was not listening yet.
    shown.show(question("b", true), start);
    assert!(shown.ignores("enter", false, start));
    shown.show(question("b", false), start);
    assert!(!shown.ignores("enter", false, start));
}

#[test]
fn the_next_question_waits_too_but_not_one_drawn_again() {
    let start = Instant::now();
    let mut shown = Shown::default();
    shown.show(question("a", true), start);
    shown.show(question("a", true), after(start, 600));
    assert!(!shown.ignores("enter", false, after(start, 601)));
    shown.show(question("b", true), after(start, 610));
    assert!(shown.ignores("enter", false, after(start, 620)));
}

#[test]
fn a_key_still_held_answers_nothing() {
    let now = Instant::now();
    let mut shown = Shown::default();
    // Whatever the prompt, even one just asked for.
    assert!(shown.ignores("enter", true, now));
    assert!(shown.ignores("escape", true, now));
    assert!(!shown.ignores("enter", false, now));
    assert!(!shown.ignores("escape", false, now));
    // A name being typed.
    assert!(!shown.ignores("a", true, now));
    assert!(!shown.ignores("backspace", true, now));
}
