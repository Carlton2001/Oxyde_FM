use super::reveal_target;

const ROW: f32 = 28.0;

#[test]
fn a_visible_row_keeps_the_tree_still() {
    assert_eq!(reveal_target(100.0, 100.0, ROW, 400.0, 2000.0, ROW), None);
    assert_eq!(reveal_target(100.0, 472.0, ROW, 400.0, 2000.0, ROW), None);
    assert_eq!(reveal_target(100.0, 300.0, ROW, 400.0, 2000.0, ROW), None);
}

#[test]
fn a_row_below_comes_in_by_the_bottom_with_a_margin() {
    // Bottom 528 + two rows, less the viewport.
    assert_eq!(
        reveal_target(100.0, 500.0, ROW, 400.0, 2000.0, ROW),
        Some(184.0)
    );
}

#[test]
fn a_row_above_comes_in_by_the_top_with_a_margin() {
    assert_eq!(
        reveal_target(500.0, 400.0, ROW, 400.0, 2000.0, ROW),
        Some(344.0)
    );
}

#[test]
fn the_target_stays_within_the_content() {
    assert_eq!(
        reveal_target(500.0, 20.0, ROW, 400.0, 2000.0, ROW),
        Some(0.0)
    );
    assert_eq!(
        reveal_target(0.0, 1980.0, ROW, 400.0, 2000.0, ROW),
        Some(1600.0)
    );
}

#[test]
fn a_short_viewport_keeps_what_margin_fits() {
    // (60 - 28) / 2 = 16 instead of two rows.
    assert_eq!(
        reveal_target(0.0, 200.0, ROW, 60.0, 2000.0, ROW),
        Some(184.0)
    );
}

#[test]
fn a_list_not_laid_out_shows_the_row_near_the_top() {
    assert_eq!(
        reveal_target(0.0, 300.0, ROW, 0.0, 2000.0, ROW),
        Some(300.0)
    );
}
