use super::*;
use std::sync::Arc;

fn entry(path: &str) -> FileEntry {
    FileEntry {
        path: path.into(),
        name: path.rsplit('/').next().unwrap().into(),
        ..Default::default()
    }
}

fn tab(paths: &[&str]) -> TabState {
    let mut tab = TabState::new("test".into(), "C:/folder".into());
    tab.files = Arc::new(paths.iter().copied().map(entry).collect());
    tab.update_cache();
    tab
}

fn created(tab: &TabState, names: &[&str], clear_filters: bool) -> CreatedItems {
    CreatedItems {
        folder: tab.path.clone(),
        names: names.iter().map(OsString::from).collect(),
        clear_filters,
        stamp: tab.selected_paths.stamp(),
        selected: false,
    }
}

#[test]
fn created_items_replace_the_selection_and_the_first_is_revealed() {
    let mut tab = tab(&["C:/folder/a.txt", "C:/folder/b.txt", "C:/folder/c.txt"]);
    tab.selected_paths = ["C:/folder/a.txt".to_owned()].into();
    tab.pending_created_items = Some(created(&tab, &["c.txt", "b.txt"], false));

    tab.select_created_items();

    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/b.txt".to_owned(), "C:/folder/c.txt".to_owned()])
    );
    assert_eq!(tab.selection_anchor.as_deref(), Some("C:/folder/b.txt"));
    assert_eq!(tab.keyboard_cursor.as_deref(), Some("C:/folder/b.txt"));
    assert_eq!(
        tab.pending_rename_reveal.as_deref(),
        Some("C:/folder/b.txt")
    );
    assert!(tab.pending_created_items.is_none());
}

#[test]
fn a_listing_without_them_keeps_them_for_the_next() {
    let mut tab = tab(&["C:/folder/a.txt"]);
    tab.pending_created_items = Some(created(&tab, &["new.zip"], true));

    tab.select_created_items();
    assert!(tab.pending_created_items.is_some());
    assert!(tab.selected_paths.is_empty());

    tab.files = Arc::new(vec![entry("C:/folder/a.txt"), entry("C:/folder/new.zip")]);
    tab.update_cache();
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/new.zip".to_owned()])
    );
}

#[test]
fn a_selection_changed_since_or_another_folder_is_left_alone() {
    let mut tab = tab(&["C:/folder/a.txt", "C:/folder/b.txt"]);
    tab.pending_created_items = Some(created(&tab, &["b.txt"], false));
    tab.selected_paths.insert("C:/folder/a.txt".into());
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/a.txt".to_owned()])
    );
    assert!(tab.pending_created_items.is_none());

    let mut moved = created(&tab, &["b.txt"], false);
    moved.folder = "C:/elsewhere".into();
    tab.pending_created_items = Some(moved);
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/a.txt".to_owned()])
    );
}

#[test]
fn filters_hide_pasted_items_but_are_cleared_for_an_archive() {
    let mut tab = tab(&["C:/folder/a.txt", "C:/folder/b.log", "C:/folder/c.txt"]);
    tab.filter_name = "txt".into();
    tab.update_cache();
    tab.pending_created_items = Some(created(&tab, &["b.log", "c.txt"], false));
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/c.txt".to_owned()])
    );

    let mut tab = tab_with_filter();
    tab.pending_created_items = Some(created(&tab, &["b.log"], true));
    tab.select_created_items();
    assert!(tab.filter_name.is_empty());
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/b.log".to_owned()])
    );
}

fn tab_with_filter() -> TabState {
    let mut tab = tab(&["C:/folder/a.txt", "C:/folder/b.log"]);
    tab.filter_name = "txt".into();
    tab.update_cache();
    tab
}

#[test]
fn items_listed_later_join_the_selection_without_scrolling_again() {
    let mut tab = tab(&["C:/folder/a.txt", "C:/folder/b.txt"]);
    tab.pending_created_items = Some(created(&tab, &["b.txt", "c.txt"], false));
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/b.txt".to_owned()])
    );
    assert!(tab.pending_created_items.is_some());

    tab.pending_rename_reveal = None;
    tab.files = Arc::new(
        ["C:/folder/a.txt", "C:/folder/b.txt", "C:/folder/c.txt"]
            .map(entry)
            .to_vec(),
    );
    tab.update_cache();
    tab.select_created_items();
    assert_eq!(
        tab.selected_paths,
        HashSet::from(["C:/folder/b.txt".to_owned(), "C:/folder/c.txt".to_owned()])
    );
    assert_eq!(tab.selection_anchor.as_deref(), Some("C:/folder/b.txt"));
    assert!(tab.pending_rename_reveal.is_none());
    assert!(tab.pending_created_items.is_none());
}
