use super::*;

#[::core::prelude::v1::test]
fn only_folders_have_a_path_to_type_over() {
    let has_path = |path: &str| TabState::new("tab".into(), path.into()).has_path();
    for path in ["/home/photos", "/home/files.zip", "__network_vincinity__"] {
        assert!(has_path(path), "{path}");
    }
    let roots = ["/home".to_owned()];
    for path in [
        "trash://".to_owned(),
        crate::app::search::search_path("/home", "a"),
        crate::app::duplicate_tab::duplicates_path(&roots, Default::default()),
    ] {
        assert!(!has_path(&path), "{path}");
    }
}
