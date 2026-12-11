use super::selection;
#[test]
fn selection_wraps_and_survives_a_shorter_menu() {
    assert_eq!(selection(None, 3, "down"), Some(0));
    assert_eq!(selection(None, 3, "up"), Some(2));
    assert_eq!(selection(Some(2), 3, "down"), Some(0));
    assert_eq!(selection(Some(0), 3, "up"), Some(2));
    assert_eq!(selection(Some(8), 2, "down"), Some(0));
    assert_eq!(selection(Some(1), 0, "end"), None);
    assert_eq!(selection(Some(1), 3, "home"), Some(0));
    assert_eq!(selection(None, 3, "end"), Some(2));
}

/// A viewport 100 px from the window's top, 300 px tall, at a 16 px rem.
fn viewport() -> gpui::Bounds<gpui::Pixels> {
    gpui::Bounds::new(
        gpui::point(gpui::px(0.0), gpui::px(100.0)),
        gpui::size(gpui::px(200.0), gpui::px(300.0)),
    )
}

#[test]
fn a_shown_span_keeps_the_offset() {
    let shown = gpui::reveal_offset(
        viewport(),
        gpui::px(-50.0),
        gpui::px(200.0),
        gpui::px(150.0),
        gpui::px(180.0),
        gpui::px(16.0),
    );
    assert_eq!(shown, None);
}

#[test]
fn the_last_control_of_barely_taller_content_reaches_the_bottom() {
    // 40 px of overflow: near both ends at once, the move down goes to the bottom.
    let y = gpui::reveal_offset(
        viewport(),
        gpui::px(0.0),
        gpui::px(40.0),
        gpui::px(380.0),
        gpui::px(410.0),
        gpui::px(16.0),
    );
    assert_eq!(y, Some(gpui::px(-40.0)));
}

#[test]
fn the_first_row_brings_its_heading_back() {
    // The row sits 60 px below the content's top, hidden above the viewport.
    let y = gpui::reveal_offset(
        viewport(),
        gpui::px(-300.0),
        gpui::px(500.0),
        gpui::px(-140.0),
        gpui::px(-110.0),
        gpui::px(16.0),
    );
    assert_eq!(y, Some(gpui::px(0.0)));
}

#[test]
fn a_far_end_stays_where_it_is() {
    // Revealing a middle row moves just enough: the top is 200 px away.
    let y = gpui::reveal_offset(
        viewport(),
        gpui::px(-400.0),
        gpui::px(500.0),
        gpui::px(80.0),
        gpui::px(110.0),
        gpui::px(16.0),
    );
    assert_eq!(y, Some(gpui::px(-380.0)));
}

#[test]
fn an_end_that_would_hide_the_span_is_not_reached() {
    // A 280 px span in a 300 px viewport: going to the top would push its bottom out.
    let y = gpui::reveal_offset(
        viewport(),
        gpui::px(-300.0),
        gpui::px(500.0),
        gpui::px(40.0),
        gpui::px(320.0),
        gpui::px(16.0),
    );
    assert_eq!(y, Some(gpui::px(-240.0)));
}
