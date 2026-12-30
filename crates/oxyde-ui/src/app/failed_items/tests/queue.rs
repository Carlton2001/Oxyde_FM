use super::super::dialog_windows::DialogKind;
use super::super::headless_tests::with_app;
use super::tests::prompt;
use super::*;

fn queued(app: &OxydeApp) -> Vec<&str> {
    let prompts = app.failed_items.iter();
    prompts.map(|prompt| prompt.operation.as_str()).collect()
}

fn ask(app: &mut OxydeApp, operations: &[&str], cx: &mut Context<OxydeApp>) {
    for operation in operations {
        let prompt = prompt(operation, FailedStep::Copy, cx);
        app.failed_items.push_back(prompt);
    }
}

#[::core::prelude::v1::test]
fn a_question_brought_back_comes_before_the_others_and_loses_none() {
    with_app(|app, cx| {
        ask(app, &["a", "b", "c"], cx);
        assert!(app.put_question_first("c", cx));
        assert_eq!(queued(app), ["c", "a", "b"]);
        assert!(app.put_question_first("c", cx));
        assert_eq!(queued(app), ["c", "a", "b"]);
        assert!(!app.put_question_first("ended", cx));
        assert_eq!(queued(app), ["c", "a", "b"]);
    });
}

/// The press lands on a button drawn before another question took the first place.
#[::core::prelude::v1::test]
fn an_answer_goes_to_the_question_it_was_given_to() {
    with_app(|app, cx| {
        ask(app, &["a", "b"], cx);
        app.put_question_first("b", cx);
        app.answer_failed_item("a", 1, Some(FailureAnswer::Skip), cx);
        assert_eq!(queued(app), ["b"]);
        // The question before the one asked now.
        app.answer_failed_item("b", 0, Some(FailureAnswer::Skip), cx);
        assert_eq!(queued(app), ["b"]);
        app.answer_failed_item("b", 1, None, cx);
        assert!(app.failed_items.is_empty());
    });
}

/// Closing a window answers the question it shows, whichever is first by then.
#[::core::prelude::v1::test]
fn closing_a_window_answers_the_question_it_shows() {
    with_app(|app, cx| {
        ask(app, &["a", "b"], cx);
        let (shown, _) = DialogKind::FailedItem.question(app).unwrap();
        app.put_question_first("b", cx);
        app.cancel_question(&shown, cx);
        assert_eq!(queued(app), ["b"]);
        // It has ended: the other one stays.
        app.cancel_question(&shown, cx);
        assert_eq!(queued(app), ["b"]);
    });
}

/// As its close button: the rest is deleted already, the operation ends without these items.
#[::core::prelude::v1::test]
fn closing_the_question_of_a_deletion_keeps_its_items() {
    with_app(|_, cx| {
        for (step, answer) in [
            (FailedStep::Deletion, Some(FailureAnswer::Skip)),
            (FailedStep::Recycling, Some(FailureAnswer::Skip)),
            (FailedStep::Copy, None),
            (FailedStep::Removal, None),
        ] {
            assert_eq!(prompt("a", step, cx).closed(), answer, "{step:?}");
        }
    });
}

/// Asked for, a question hears the keyboard at once; come back behind another one, it opens
/// by itself again.
#[::core::prelude::v1::test]
fn only_the_question_brought_back_last_was_asked_for() {
    with_app(|app, cx| {
        let by_itself = |app: &OxydeApp| DialogKind::FailedItem.question(app).unwrap().1;
        ask(app, &["a", "b"], cx);
        assert!(by_itself(app));
        app.put_question_first("a", cx);
        assert!(!by_itself(app));
        app.put_question_first("b", cx);
        assert!(!by_itself(app));
        app.answer_failed_item("b", 1, Some(FailureAnswer::Skip), cx);
        assert_eq!(queued(app), ["a"]);
        assert!(by_itself(app));
    });
}

/// The operations window asks over itself only while no browsing window can.
#[::core::prelude::v1::test]
fn the_operations_window_asks_when_no_browsing_window_is_left() {
    with_app(|app, cx| {
        assert!(!app.question_without_window());
        ask(app, &["a"], cx);
        app.failed_items[0].window = Some(WindowId::from(7));
        assert!(app.question_without_window());
        // Another browsing window than the one it was asked in will do.
        super::super::headless_tests::main_window(app, 8, cx);
        assert!(!app.question_without_window());
    });
}

/// Its window goes with it: a question shows over the main window it was asked in.
#[::core::prelude::v1::test]
fn a_question_asked_in_another_window_opens_a_window_of_its_own() {
    with_app(|app, cx| {
        ask(app, &["a", "b", "c"], cx);
        for (index, window) in [7, 7, 8].into_iter().enumerate() {
            app.failed_items[index].window = Some(WindowId::from(window));
        }
        let first = DialogKind::FailedItem.request(app);
        app.put_question_first("b", cx);
        assert_eq!(DialogKind::FailedItem.request(app), first);
        app.put_question_first("c", cx);
        assert_ne!(DialogKind::FailedItem.request(app), first);
    });
}
