//! What typing and composing leave to undo, on a field of a hidden window.
use super::{Redo, TextInput, Undo};
use gpui::*;
use std::{cell::Cell, rc::Rc};

fn type_text(input: &mut TextInput, text: &str, window: &mut Window, cx: &mut Context<TextInput>) {
    for letter in text.chars() {
        input.replace_text_in_range(None, &letter.to_string(), window, cx);
    }
}

#[::core::prelude::v1::test]
#[ignore = "Requires a native GPUI renderer; run explicitly in isolation"]
fn typed_and_composed_text_is_undone_by_words() {
    let done = Rc::new(Cell::new(false));
    let ran = done.clone();
    gpui_platform::application().run(move |cx| {
        cx.set_global(crate::theme::OxydeTheme::for_id(Default::default()));
        cx.set_global(crate::i18n::I18n::default());
        let options = WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        };
        let window = cx
            .open_window(options, |window, cx| {
                cx.new(|cx| {
                    TextInput::new(
                        cx,
                        "",
                        String::new(),
                        |_, _, _| {},
                        |_, _| {},
                        |_, _| {},
                        |_, _, _, _, _| {},
                        Default::default(),
                        window,
                    )
                })
            })
            .unwrap();
        window
            .update(cx, |input, window, cx| {
                type_text(input, "abc def", window, cx);
                for before in ["abc ", "abc", ""] {
                    input.undo(&Undo, window, cx);
                    assert_eq!(input.content(), before);
                }
                // Typing after an undo leaves nothing to redo.
                type_text(input, "xy", window, cx);
                input.redo(&Redo, window, cx);
                assert_eq!(input.content(), "xy");

                // Pasted text is a step of its own, as is the word typed over a selection.
                input.set_content("a.jpg".into(), cx);
                input.selected_range = 0..1;
                type_text(input, "new", window, cx);
                input.undo(&Undo, window, cx);
                assert_eq!(input.content(), "a.jpg");
                input.set_content(String::new(), cx);
                input.insert_text("C:", window, cx);
                type_text(input, "ab", window, cx);
                input.undo(&Undo, window, cx);
                assert_eq!(input.content(), "C:");

                // A dead key in the middle of a word stays in its step.
                input.set_content(String::new(), cx);
                type_text(input, "t", window, cx);
                input.replace_and_mark_text_in_range(None, "^", None, window, cx);
                input.replace_text_in_range(None, "ê", window, cx);
                type_text(input, "te", window, cx);
                input.undo(&Undo, window, cx);
                assert_eq!(input.content(), "");
                input.redo(&Redo, window, cx);
                assert_eq!(input.content(), "tête");

                // A composition given up leaves no step.
                input.replace_and_mark_text_in_range(None, "k", None, window, cx);
                input.replace_text_in_range(None, "", window, cx);
                input.undo(&Undo, window, cx);
                assert_eq!(input.content(), "");
                ran.set(true);
            })
            .unwrap();
        cx.defer(|cx| cx.quit());
    });
    assert!(done.get());
}
