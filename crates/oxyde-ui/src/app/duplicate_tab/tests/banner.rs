use super::super::result_tests::{entry, tab};
use super::*;

#[::core::prelude::v1::test]
fn a_location_goes_by_its_folder_and_a_volume_by_its_root() {
    let separator = std::path::MAIN_SEPARATOR;
    assert_eq!(
        location_name(&format!("root{separator}Photos{separator}")),
        "Photos"
    );
    assert_eq!(location_name("/"), "/");
    #[cfg(windows)]
    assert_eq!(location_name(r"C:\"), "C:");
}

#[::core::prelude::v1::test]
fn folding_all_then_unfolding_covers_every_group() {
    let mut tab = tab(
        vec![
            entry("a/x", 0),
            entry("b/x", 0),
            entry("a/y", 1),
            entry("b/y", 1),
        ],
        Default::default(),
    );
    assert!(tab.has_open_duplicates());
    tab.toggle_all_duplicates();
    assert_eq!(tab.collapsed_groups.len(), 2);
    assert!(!tab.has_open_duplicates());
    tab.toggle_all_duplicates();
    assert!(tab.collapsed_groups.is_empty());
}
