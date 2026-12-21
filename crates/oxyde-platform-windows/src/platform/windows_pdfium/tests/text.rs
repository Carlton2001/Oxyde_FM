use super::*;

fn real(code: char, left: f32) -> Char {
    Char {
        code: code as u32,
        generated: false,
        bounds: Some([left, 0.1, left + 0.01, 0.12]),
    }
}

fn generated(code: u32) -> Char {
    Char {
        code,
        generated: true,
        // PDFium's boxes for added characters are not where they show.
        bounds: Some([0.0, 0.0, 0.5, 0.5]),
    }
}

#[test]
fn line_ends_become_a_single_break_with_one_box_per_character() {
    let page = assemble(vec![
        real('a', 0.1),
        generated(' ' as u32),
        real('b', 0.2),
        generated(0x0D),
        generated(0x0A),
        real('c', 0.1),
    ]);
    assert_eq!(page.text, "a b\nc");
    assert_eq!(page.boxes.len(), 5);
    // Added characters take an empty box where the previous one ends.
    assert_eq!(page.boxes[1], [0.1 + 0.01, 0.1, 0.1 + 0.01, 0.12]);
    assert_eq!(page.boxes[3], [0.2 + 0.01, 0.1, 0.2 + 0.01, 0.12]);
}

#[test]
fn surrogate_pairs_make_one_character_and_lone_halves_a_replacement() {
    let pair = [0xD83D, 0xDE00].map(|code| Char {
        code,
        generated: false,
        bounds: Some([0.1, 0.1, 0.2, 0.2]),
    });
    let mut chars: Vec<_> = pair.into_iter().collect();
    chars.push(Char {
        code: 0xDC00,
        generated: false,
        bounds: None,
    });
    let page = assemble(chars);
    assert_eq!(page.text, "😀\u{FFFD}");
    assert_eq!(page.boxes.len(), 2);
}

#[test]
fn control_characters_are_dropped_and_missing_boxes_borrow_the_next() {
    let page = assemble(vec![
        Char {
            code: 'x' as u32,
            generated: false,
            bounds: None,
        },
        generated(0x01),
        real('y', 0.3),
        Char {
            code: 0x02,
            generated: false,
            bounds: Some([0.4, 0.1, 0.41, 0.12]),
        },
    ]);
    assert_eq!(page.text, "xy-");
    assert_eq!(page.boxes[0], [0.3, 0.1, 0.3, 0.12]);
    assert_eq!(assemble(Vec::new()), PdfPageText::default());
}
