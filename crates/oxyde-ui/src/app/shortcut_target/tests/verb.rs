use super::names_target_location;
use oxyde_platform_api::models::WinMenuItem;

#[test]
fn only_the_location_command_of_one_shortcut_is_oxydes() {
    let entry = |verb: Option<&str>| WinMenuItem {
        verb: verb.map(str::to_owned),
        ..Default::default()
    };
    let location = entry(Some("OpenContaining"));
    let one = ["C:/a.lnk".to_owned()];
    let two = ["C:/a.lnk".to_owned(), "C:/b.lnk".to_owned()];
    assert!(names_target_location(&one, &location, false));
    assert!(!names_target_location(&two, &location, false));
    assert!(!names_target_location(&one, &location, true));
    assert!(!names_target_location(&one, &entry(Some("open")), false));
    assert!(!names_target_location(&one, &entry(None), false));
}
