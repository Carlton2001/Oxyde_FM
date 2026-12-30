use super::*;

#[test]
fn a_record_gives_its_date_in_utc_or_none() {
    let seconds = |date: [u8; 7]| recorded(&date).map(|time| time.seconds);
    assert_eq!(seconds([109, 2, 13, 23, 31, 30, 0]), Some(1_234_567_890));
    // One hour ahead of UTC, then five behind.
    assert_eq!(seconds([109, 2, 14, 0, 31, 30, 4]), Some(1_234_567_890));
    let behind = (-20i8) as u8;
    assert_eq!(
        seconds([109, 2, 13, 18, 31, 30, behind]),
        Some(1_234_567_890)
    );
    // Not recorded, or nonsense: the file is extracted all the same, dated today.
    assert_eq!(seconds([0; 7]), None);
    assert_eq!(seconds([109, 13, 1, 0, 0, 0, 0]), None);
    assert_eq!(seconds([109, 2, 30, 0, 0, 0, 0]), None);
    assert_eq!(seconds([255; 7]), None);
}
