use super::{reading_time, surplus, LONGEST};
use crate::app::headless_tests::{main_window, with_app};
use crate::app::toasts::{Toast, ToastAction, ToastKind};
use crate::i18n::Message;
use std::time::Duration;

fn card(kind: ToastKind) -> Toast {
    Toast::new(kind, Message::ToastFailed, String::new(), 0)
}

fn cards(kinds: &[ToastKind]) -> Vec<Toast> {
    kinds.iter().map(|kind| card(*kind)).collect()
}

#[test]
fn a_longer_message_shows_longer_up_to_a_limit() {
    let short = reading_time("Copy finished");
    assert!(short < ToastKind::Success.shown_at_least());
    // The longest refusals of Undo have about a hundred characters.
    assert!(reading_time(&"a".repeat(108)) > Duration::from_secs(7));
    assert_eq!(reading_time(&"a".repeat(5000)), LONGEST);
}

#[test]
fn good_news_never_takes_the_place_of_a_problem() {
    use ToastKind::{Error, Info, Success, Warning};
    assert_eq!(
        surplus(&cards(&[Error, Error, Error, Error, Success])),
        None
    );
    let mixed = cards(&[Error, Info, Warning, Success, Error, Success]);
    assert_eq!(surplus(&mixed), Some(1));
    let problems = [Error, Warning, Error, Error, Error];
    let with = |more: &[ToastKind]| surplus(&cards(&[&problems[..], more].concat()));
    assert_eq!(with(&[Success]), None);
    assert_eq!(with(&[Success, Info]), Some(5));
    assert_eq!(with(&[Success, Error]), Some(5));
    assert_eq!(with(&[Error]), Some(0));
}

#[test]
fn a_card_that_waits_to_be_read_leaves_last() {
    let mut toasts = cards(&[ToastKind::Error; 6]);
    toasts[0].message = Message::InterruptedOutputClosed;
    toasts[1].action = Some(ToastAction::ExtractArchive("packed.zip".into()));
    assert_eq!(surplus(&toasts), Some(2));
}

#[test]
fn a_problem_waits_for_the_user_and_good_news_does_not() {
    with_app(|app, cx| {
        let window = main_window(app, 1, cx);
        app.enter_window(window);
        app.toast(ToastKind::Error, Message::ToastFailed, "a".into(), 0, cx);
        app.toast(ToastKind::Success, Message::ToastUndo, String::new(), 0, cx);
        let ids: Vec<_> = app.toasts.iter().map(|toast| toast.id).collect();
        // No window is active here.
        for id in &ids {
            app.toast_expired(*id, cx);
        }
        assert!(app.toasts[0].due && !app.toasts[0].leaving);
        assert!(app.toasts[1].leaving);
        app.toasts_seen(window, cx);
        assert!(!app.toasts[0].due);
    });
}

#[test]
fn a_card_under_the_pointer_stays() {
    with_app(|app, cx| {
        app.toast(ToastKind::Info, Message::ToastCopied, String::new(), 0, cx);
        let id = app.toasts[0].id;
        app.toast_hovered(id, true, cx);
        app.toast_expired(id, cx);
        assert!(app.toasts[0].due && !app.toasts[0].leaving);
        app.toast_hovered(id, false, cx);
        assert!(!app.toasts[0].due);
        app.toast_expired(id, cx);
        assert!(app.toasts[0].leaving);
    });
}

#[test]
fn the_same_refusal_shows_once() {
    with_app(|app, cx| {
        for detail in ["a", "b", "a"] {
            app.toast(ToastKind::Error, Message::ToastFailed, detail.into(), 0, cx);
        }
        assert_eq!(app.toasts.len(), 2);
    });
}
