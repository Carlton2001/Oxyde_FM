use super::*;

#[test]
fn a_long_wait_is_announced_and_a_conversion_explained() {
    assert_eq!(reason(true, 1), Held::Converted);
    assert_eq!(reason(true, LONG + 1), Held::Converted);
    assert_eq!(reason(false, LONG), Held::Short);
    assert_eq!(reason(false, 330_476_000), Held::Long(12));
}

#[test]
fn only_a_short_video_given_as_it_is_starts_by_itself() {
    assert!(reason(false, LONG).starts_alone());
    assert!(!reason(false, LONG + 1).starts_alone());
    assert!(!reason(true, 1).starts_alone());
}
