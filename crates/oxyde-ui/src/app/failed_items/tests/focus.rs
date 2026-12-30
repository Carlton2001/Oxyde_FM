use super::super::headless_tests::with_app;
use super::*;

/// What `operation` asks for the first time, about `step`.
pub(super) fn prompt(operation: &str, step: FailedStep, cx: &mut App) -> FailedItemPrompt {
    FailedItemPrompt {
        operation: operation.into(),
        item: FailedItem {
            question: 1,
            step,
            source: "source".into(),
            destination: "destination".into(),
            cause: String::new(),
            others: true,
            retry: true,
            anyway: false,
            administrator: true,
            skips_trash: false,
            names: Vec::new(),
            count: 1,
        },
        window: None,
        brought_back: false,
        cancel: cx.focus_handle(),
        skip_all: cx.focus_handle(),
        skip: cx.focus_handle(),
        anyway: cx.focus_handle(),
        retry: cx.focus_handle(),
        administrator: cx.focus_handle(),
    }
}

/// The question of `step`, with the button Enter would press.
fn focused(step: FailedStep, answers: fn(&FailedItemPrompt) -> &FocusHandle) {
    with_app(move |_, cx| {
        let prompt = prompt("operation", step, cx);
        assert!(
            prompt.default_focus() == answers(&prompt),
            "{:?}",
            prompt.item.step
        );
    });
}

#[::core::prelude::v1::test]
fn enter_never_deletes_for_good() {
    focused(FailedStep::Deletion, |prompt| &prompt.cancel);
    focused(FailedStep::Recycling, |prompt| &prompt.administrator);
    focused(FailedStep::Copy, |prompt| &prompt.administrator);
}
