use super::clamped;
use gpui::px;

#[test]
fn a_wheel_overshoot_at_the_start_returns_to_the_start() {
    // The content overflows by less than one wheel notch.
    assert_eq!(clamped(px(48.0), 20.0), Some(px(0.0)));
    assert_eq!(clamped(px(8.0), 20.0), Some(px(0.0)));
}

#[test]
fn an_offset_past_the_end_stops_at_the_end() {
    assert_eq!(clamped(px(-48.0), 20.0), Some(px(-20.0)));
}

#[test]
fn an_offset_within_range_is_kept() {
    assert_eq!(clamped(px(0.0), 20.0), None);
    assert_eq!(clamped(px(-12.0), 20.0), None);
    assert_eq!(clamped(px(-20.0), 20.0), None);
}

#[test]
fn content_that_fits_stays_at_the_start() {
    assert_eq!(clamped(px(-5.0), 0.0), Some(px(0.0)));
    assert_eq!(clamped(px(-5.0), -3.0), Some(px(0.0)));
}
