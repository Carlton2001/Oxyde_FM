use super::super::super::duplicate_tab::duplicates_path;
use super::super::super::search::search_path;
use super::*;

#[::core::prelude::v1::test]
fn the_active_tab_tells_where_to_search() {
    let from = |path: &str| searched_from(&TabState::new("tab".into(), path.into()));
    assert_eq!(from("/home/photos"), ["/home/photos"]);
    // Its own search looked there already: those folders, not its results.
    let roots = ["/home".to_owned(), "/data".to_owned()];
    let options = DuplicateSearchOptions::default();
    assert_eq!(from(&duplicates_path(&roots, options)), roots);
    assert_eq!(from(&search_path("/home/photos", "a")), ["/home/photos"]);
    for path in ["trash://", "__network_vincinity__", "viewer://"] {
        assert!(from(path).is_empty(), "{path}");
    }
    let mut archive = TabState::new("tab".into(), "/home/files.zip".into());
    archive.archive_root = Some("/home/files.zip".into());
    assert!(searched_from(&archive).is_empty());
}
