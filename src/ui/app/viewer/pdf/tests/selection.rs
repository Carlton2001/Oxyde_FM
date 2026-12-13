use super::*;
use oxyde_lib::platform::PdfPageText;

fn laid_out(text: &str) -> Arc<PageText> {
    let boxes = text
        .chars()
        .enumerate()
        .map(|(index, _)| {
            let x = index as f32 * 0.01;
            [x, 0.1, x + 0.01, 0.12]
        })
        .collect();
    Arc::new(PageText::from(PdfPageText {
        text: text.into(),
        boxes,
    }))
}

#[::core::prelude::v1::test]
fn a_selection_covers_whole_middle_pages_and_parts_of_its_ends() {
    let selection = Selection {
        anchor: (3, 4),
        head: (1, 2),
    };
    assert_eq!(selection.within(0), None);
    assert_eq!(selection.within(1), Some(2..END));
    assert_eq!(selection.within(2), Some(0..END));
    assert_eq!(selection.within(3), Some(0..4));
    assert_eq!(selection.within(4), None);
    let caret = Selection {
        anchor: (2, 5),
        head: (2, 5),
    };
    assert_eq!(caret.within(2), None);
}

#[::core::prelude::v1::test]
fn copied_pages_are_joined_by_a_single_line_break() {
    let pages = vec![
        (0, 2..END, Some(laid_out("one\ntwo"))),
        (1, 0..END, Some(laid_out("three\n"))),
        (2, 0..END, Some(laid_out(""))),
        (3, 0..2, Some(laid_out("four"))),
    ];
    let text = gather(pages, |_| unreachable!("all pages are laid out")).unwrap();
    assert_eq!(text, "e\ntwo\nthree\nfo");
}

#[::core::prelude::v1::test]
fn pages_not_laid_out_are_read_and_errors_stop_the_copy() {
    let mut read = Vec::new();
    let pages = vec![(0, 0..END, None), (1, 0..3, Some(laid_out("abcdef")))];
    let text = gather(pages, |page| {
        read.push(page);
        Ok(laid_out("read"))
    })
    .unwrap();
    assert_eq!((text.as_str(), read), ("read\nabc", vec![0]));
    let failed = gather(vec![(0, 0..END, None)], |_| Err("gone".into()));
    assert_eq!(failed, Err(CopyFailure::Error("gone".into())));
}

#[::core::prelude::v1::test]
fn a_drag_after_a_shift_press_keeps_the_anchor() {
    let caret = |position: Position| (position, position);
    let mut state = State::default();
    // A press then a drag, released, then Select all.
    state.current = Some(state.pointed(true, false, (1, 4), caret((1, 4))));
    state.current = Some(state.pointed(false, false, (1, 9), caret((1, 9))));
    state.current = Some(Selection {
        anchor: (0, 0),
        head: (2, END),
    });
    // Shift+press, then a drag: the anchor stays at the document's start.
    state.current = Some(state.pointed(true, true, (1, 6), caret((1, 6))));
    let expected = |head| Selection {
        anchor: (0, 0),
        head,
    };
    assert_eq!(state.current, Some(expected((1, 6))));
    assert_eq!(
        state.pointed(false, false, (1, 7), caret((1, 7))),
        expected((1, 7))
    );
}
