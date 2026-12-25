use super::super::result_tests::{entry, filter, tab};
use super::*;

#[test]
fn a_group_is_one_file_only_when_all_its_names_are() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
    for name in ["linked", "single", "copy"] {
        std::fs::write(path(name), b"0123456789").unwrap();
    }
    std::fs::hard_link(path("linked"), path("link")).unwrap();
    let file = |name: &str, group: u32| FileEntry {
        size: 10,
        ..entry(&path(name), group)
    };
    let listing = Listing::new(
        vec![
            file("linked", 0),
            file("link", 0),
            file("single", 1),
            file("copy", 1),
        ],
        &[],
    );
    let read = |known: &HashMap<_, _>| one_file_groups(&listing, known, &AtomicBool::new(false));
    let found = read(&HashMap::new());
    assert_eq!(found[&(0, 0)], (2, true));
    assert_eq!(found[&(1, 0)], (2, false));
    // Known already, a group is not read again unless it lost a file.
    let known = HashMap::from([((0, 0), (2, false)), ((1, 0), (3, true))]);
    let found = read(&known);
    assert_eq!(found[&(0, 0)], (2, false));
    assert_eq!(found[&(1, 0)], (2, false));
}

#[test]
fn coming_back_to_the_results_brings_their_filters_back() {
    let mut tab = tab(
        vec![
            entry("a/x", 0),
            entry("b/x", 0),
            entry("a/y", 1),
            entry("b/y", 1),
        ],
        Default::default(),
    );
    tab.search_text = "x".into();
    tab.filter_name = "x".into();
    filter(&mut tab);
    assert!(tab.filters_duplicates());
    // A folder visited meanwhile has filters of its own.
    tab.search_text.clear();
    tab.clear_column_filters();
    tab.return_to_duplicates();
    assert_eq!(
        (tab.search_text.as_str(), tab.filter_name.as_str()),
        ("x", "x")
    );
    tab.search_text.clear();
    tab.clear_column_filters();
    assert!(!tab.filters_duplicates());
    tab.duplicate_groups_mut().unwrap().tree.toggle_ignored("a");
    assert!(tab.filters_duplicates());
}

#[test]
fn a_tab_without_duplicates_has_no_table() {
    assert!(tab(Vec::new(), Default::default())
        .duplicate_groups()
        .is_none());
}
