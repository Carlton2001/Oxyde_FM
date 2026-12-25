use super::actionable_drop_paths;

#[test]
fn self_and_same_directory_drops_do_nothing() {
    let root = std::env::temp_dir().join("oxyde-drop");
    let item = root.join("folder");
    let path = item.to_string_lossy().into_owned();
    assert!(actionable_drop_paths(vec![path.clone()], &path).is_empty());
    assert!(actionable_drop_paths(vec![path], &root.to_string_lossy()).is_empty());
}

#[test]
fn mixed_drop_keeps_only_items_that_change_directory() {
    let root = std::env::temp_dir().join("oxyde-drop");
    let target = root.join("target");
    let foreign = root
        .join("other")
        .join("file")
        .to_string_lossy()
        .into_owned();
    let local = target.join("file").to_string_lossy().into_owned();
    assert_eq!(
        actionable_drop_paths(vec![local, foreign.clone()], &target.to_string_lossy()),
        vec![foreign]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_self_drop_ignores_case_and_separator_variants() {
    assert!(actionable_drop_paths(vec!["C:\\Folder\\Item".into()], "c:/folder/item/").is_empty());
}

#[cfg(target_os = "windows")]
#[test]
fn what_a_phone_holds_is_dropped_but_not_the_phone_itself() {
    assert!(super::droppable(&[r"C:\file".into()]));
    assert!(super::droppable(&["mtp://Pixel 7/Internal/DCIM".into()]));
    assert!(!super::droppable(&["mtp://Pixel 7".into()]));
    // Already where it is dropped.
    let photo = "mtp://Pixel 7/Internal/DCIM/a.jpg".to_string();
    assert!(actionable_drop_paths(vec![photo.clone()], "mtp://Pixel 7/Internal/DCIM").is_empty());
    assert_eq!(
        actionable_drop_paths(vec![photo.clone()], "mtp://Pixel 7/Internal"),
        [photo]
    );
}
