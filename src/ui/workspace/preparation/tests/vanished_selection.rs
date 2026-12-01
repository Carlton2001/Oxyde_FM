use super::*;

fn entry(name: &str) -> FileEntry {
    FileEntry {
        name: name.into(),
        path: format!("/fixture/{name}"),
        ..Default::default()
    }
}

fn listed(tab: &mut TabState, names: &[&str]) {
    let files = names
        .iter()
        .map(|name| entry(name))
        .collect::<Vec<_>>()
        .into();
    assert!(tab.apply_preparation(tab.preparation(FileUpdate::Listing(files)).calculate()));
}

#[test]
fn a_selected_entry_gone_from_the_listing_leaves_the_selection() {
    let mut tab = TabState::new("tab".into(), "/fixture".into());
    listed(&mut tab, &["a", "b", "c"]);
    tab.selected_paths = ["/fixture/a".to_owned(), "/fixture/b".to_owned()].into();
    listed(&mut tab, &["a", "c"]);
    assert_eq!(tab.selected_paths, HashSet::from(["/fixture/a".to_owned()]));
}

#[test]
fn a_selection_made_ahead_of_its_listing_waits_for_it() {
    let mut tab = TabState::new("tab".into(), "/fixture".into());
    listed(&mut tab, &["a"]);
    // Pasted items selected before the listing that shows them.
    tab.selected_paths = ["/fixture/a".to_owned(), "/fixture/new".to_owned()].into();
    listed(&mut tab, &["a"]);
    assert_eq!(tab.selected_paths.len(), 2);
    let stamp = tab.selected_paths.stamp();
    listed(&mut tab, &["a", "new"]);
    assert_eq!(tab.selected_paths.len(), 2);
    // Nothing vanished: the selection keeps its stamp, the list is not redrawn for it.
    assert_eq!(tab.selected_paths.stamp(), stamp);
}

#[test]
fn appended_results_never_drop_the_selection() {
    let mut tab = TabState::new("tab".into(), "/fixture".into());
    listed(&mut tab, &["a"]);
    tab.selected_paths = ["/fixture/a".to_owned()].into();
    let more = vec![entry("b")].into();
    assert!(tab.apply_preparation(tab.preparation(FileUpdate::Append(more)).calculate()));
    assert_eq!(tab.selected_paths.len(), 1);
}
