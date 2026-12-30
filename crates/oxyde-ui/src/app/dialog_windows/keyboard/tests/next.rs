use super::*;

struct Nothing;
impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn window(id: u64) -> AnyWindowHandle {
    WindowHandle::<Nothing>::new(id.into()).into()
}

#[::core::prelude::v1::test]
fn the_keyboard_goes_back_to_the_question_over_the_same_main_window() {
    let (main, other) = (window(1), window(2));
    let question = |id, over: AnyWindowHandle| Waiting {
        question: window(id),
        over: over.window_id(),
        locks: false,
    };
    let waiting = [question(10, other), question(11, main), question(12, main)];
    let after = |kind, before| next(kind, &waiting, main.window_id(), before);
    let next = |before| after(DialogKind::Rename, before);
    // The one that had it, else one that waits: another application had it.
    assert_eq!(next(Some(window(12))), Some(window(12)));
    assert_eq!(next(Some(other)), Some(window(11)));
    assert_eq!(next(None), Some(window(11)));
    // The user opened the prompt from the main window, or it came while they were there.
    assert_eq!(next(Some(main)), None);
    let notice = after(DialogKind::Notice, Some(main));
    assert_eq!(notice, Some(window(11)));
}

/// Declined, the question before continuing as administrator gives way to the name again.
#[::core::prelude::v1::test]
fn a_question_does_not_cover_the_prompt_that_follows() {
    let main = window(1);
    let waiting = [(10, false), (11, true)].map(|(id, locks)| Waiting {
        question: window(id),
        over: main.window_id(),
        locks,
    });
    let next = |waiting| next(DialogKind::Administrator, waiting, main.window_id(), None);
    assert_eq!(next(&waiting[..1]), Some(window(10)));
    assert_eq!(next(&waiting), None);
}

#[::core::prelude::v1::test]
fn without_a_question_the_main_window_keeps_it() {
    let (main, other) = (window(1), window(2));
    let elsewhere = [Waiting {
        question: window(10),
        over: other.window_id(),
        locks: false,
    }];
    assert_eq!(
        next(DialogKind::Notice, &elsewhere, main.window_id(), None),
        None
    );
    assert_eq!(
        next(DialogKind::Notice, &[], main.window_id(), Some(window(10))),
        None
    );
}
