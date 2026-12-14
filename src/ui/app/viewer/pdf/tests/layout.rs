use super::*;

/// Characters 0.1 wide from `left` on a band `top`..`top + 0.05`, then a line break.
fn line(text: &str, left: f32, top: f32, step: f32) -> (String, Vec<[f32; 4]>) {
    let mut boxes: Vec<[f32; 4]> = (0..text.chars().count())
        .map(|index| {
            let x = left + step * index as f32;
            [x.min(x + step), top, x.max(x + step), top + 0.05]
        })
        .collect();
    let end = boxes.last().map_or(left, |side| side[2]);
    boxes.push([end, top, end, top + 0.05]);
    (format!("{text}\n"), boxes)
}

fn page(lines: &[(&str, f32, f32, f32)]) -> PageText {
    let mut page = PdfPageText::default();
    for (text, left, top, step) in lines {
        let (text, boxes) = line(text, *left, *top, *step);
        page.text.push_str(&text);
        page.boxes.extend(boxes);
    }
    page.into()
}

#[test]
fn a_point_falls_before_or_after_the_nearest_character() {
    let page = page(&[("ab cd", 0.1, 0.1, 0.1), ("ef", 0.1, 0.2, 0.1)]);
    assert_eq!(page.position_at(0.12, 0.12, 1.0), 0);
    assert_eq!(page.position_at(0.18, 0.12, 1.0), 1);
    // Past a line's end, and in the left margin of the next line.
    assert_eq!(page.position_at(0.9, 0.12, 1.0), 5);
    assert_eq!(page.position_at(0.0, 0.22, 1.0), 6);
    // Above and below the text: its first and last lines.
    assert_eq!(page.position_at(0.15, 0.0, 1.0), 0);
    assert_eq!(page.position_at(0.9, 0.9, 1.0), 8);
}

#[test]
fn a_point_between_columns_stays_with_the_nearer_column() {
    // Two columns, the left one with a paragraph gap under its first line.
    let page = page(&[
        ("left", 0.05, 0.1, 0.05),
        ("left", 0.05, 0.17, 0.05),
        ("right", 0.6, 0.14, 0.05),
    ]);
    // In that gap, level with the right column's line.
    let position = page.position_at(0.1, 0.16, 0.7);
    assert!(position < 10, "picked the right column: {position}");
    assert!(page.position_at(0.62, 0.16, 0.7) >= 10);
}

#[test]
fn a_point_past_a_short_line_stays_on_it() {
    // A long line above a short one, both from the same left edge.
    let page = page(&[("abcdefgh", 0.1, 0.1, 0.1), ("ij", 0.1, 0.16, 0.1)]);
    // Level with the short line, right of its end: its end, not the long line.
    assert_eq!(page.position_at(0.6, 0.17, 1.0), 11);
}

#[test]
fn only_points_on_a_line_are_on_text() {
    let page = page(&[("ab", 0.1, 0.1, 0.1)]);
    assert!(page.on_line(0.15, 0.12));
    assert!(!page.on_line(0.15, 0.5));
    assert!(!page.on_line(0.9, 0.12));
}

#[test]
fn a_point_in_the_bottom_margin_reaches_the_last_lines() {
    // A full-width title above a short last line.
    let page = page(&[("title", 0.05, 0.02, 0.18), ("end", 0.05, 0.1, 0.05)]);
    assert_eq!(page.position_at(0.9, 0.9, 0.7), 9);
}

#[test]
fn right_to_left_lines_place_the_caret_on_the_reading_side() {
    let page = page(&[("abc", 0.7, 0.1, -0.1)]);
    // `a` spans 0.6–0.7: its right half comes before it in reading order.
    assert_eq!(page.position_at(0.68, 0.12, 1.0), 0);
    assert_eq!(page.position_at(0.62, 0.12, 1.0), 1);
}

#[test]
fn highlights_cover_each_line_crossed_as_one_band() {
    let page = page(&[("ab cd", 0.1, 0.1, 0.1), ("ef", 0.1, 0.2, 0.1)]);
    let bands = page.highlights(3..7);
    assert_eq!(bands.len(), 2);
    assert!((bands[0][0] - 0.4).abs() < 1e-6 && (bands[0][2] - 0.6).abs() < 1e-6);
    assert!((bands[1][0] - 0.1).abs() < 1e-6 && (bands[1][2] - 0.2).abs() < 1e-6);
    assert!(
        page.highlights(5..6).is_empty(),
        "a line break alone has no band"
    );
    assert_eq!(page.highlights(0..usize::MAX).len(), 2);
}

#[test]
fn words_lines_and_slices_use_character_positions() {
    let page = page(&[("été là", 0.1, 0.1, 0.1), ("x", 0.1, 0.2, 0.1)]);
    assert_eq!(page.word_at(1), 0..3);
    assert_eq!(page.slice(page.word_at(5)), "là");
    assert_eq!(page.line_at(4), 0..6);
    assert_eq!(page.line_at(7), 7..8);
    assert_eq!(page.slice(2..8), "é là\nx");
    assert_eq!(page.slice(7..usize::MAX), "x\n");
    // A reversed range, as a backward drag gives, slices nothing.
    #[allow(clippy::reversed_empty_ranges)]
    let backward = 9..2;
    assert_eq!(page.slice(backward), "");
}

#[test]
fn text_and_boxes_are_cut_to_match_and_an_empty_page_answers_zero() {
    let longer = PageText::from(PdfPageText {
        text: "abc".into(),
        boxes: vec![[0.0, 0.0, 0.1, 0.1]],
    });
    assert_eq!(longer.len(), 1);
    assert_eq!(longer.slice(0..usize::MAX), "a");
    let empty = PageText::from(PdfPageText::default());
    assert_eq!(empty.position_at(0.5, 0.5, 1.0), 0);
    assert!(empty.highlights(0..usize::MAX).is_empty());
}
