use super::Opened;

#[test]
fn only_an_untouched_window_of_another_location_is_replaced() {
    let values = vec!["report".to_owned(), "C:/a".to_owned()];
    let flags = [false, false, true, false, false, false];
    let opened = Opened {
        tab: "C:/a".into(),
        values: values.clone(),
        flags,
        unit: 1,
    };
    assert!(!opened.outdated("C:/a", &values, flags, 1));
    assert!(opened.outdated("C:/b", &values, flags, 1));
    // What was typed or chosen stays.
    let typed = vec!["other".to_owned(), "C:/a".to_owned()];
    assert!(!opened.outdated("C:/b", &typed, flags, 1));
    assert!(!opened.outdated("C:/b", &values, [true; 6], 1));
    assert!(!opened.outdated("C:/b", &values, flags, 0));
}
