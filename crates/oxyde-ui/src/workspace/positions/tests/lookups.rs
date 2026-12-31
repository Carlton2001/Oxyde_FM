use super::*;

fn tab(names: impl IntoIterator<Item = String>) -> TabState {
    let mut tab = TabState::new("test".into(), "/folder".into());
    tab.files = Arc::new(
        names
            .into_iter()
            .map(|name| FileEntry {
                path: format!("/folder/{name}"),
                name,
                ..Default::default()
            })
            .collect(),
    );
    tab.update_cache();
    tab
}

fn numbered(count: usize) -> impl Iterator<Item = String> {
    (0..count).map(|index| format!("{index:04}.txt"))
}

fn scanned(tab: &TabState) -> Vec<&str> {
    let paths = tab.filtered_files().iter().map(|file| file.path.as_str());
    paths
        .filter(|path| tab.selected_paths.contains(*path))
        .collect()
}

fn shown(tab: &TabState) -> Vec<&str> {
    let files = tab.shown_selection().into_iter();
    files.map(|file| file.path.as_str()).collect()
}

#[test]
fn a_few_selected_files_come_in_the_order_of_the_list() {
    let mut tab = tab(numbered(400));
    tab.selected_paths = ["0300.txt", "0002.txt", "gone.txt", "0117.txt"]
        .map(|name| format!("/folder/{name}"))
        .into();
    assert_eq!(
        shown(&tab),
        ["/folder/0002.txt", "/folder/0117.txt", "/folder/0300.txt"]
    );
}

#[test]
fn many_selected_files_are_those_of_the_whole_list() {
    let mut tab = tab(numbered(80));
    tab.selected_paths = (0..60)
        .map(|index| format!("/folder/{index:04}.txt"))
        .collect();
    assert_eq!(shown(&tab).len(), 60);
    assert_eq!(shown(&tab), scanned(&tab));
}

#[test]
fn a_path_listed_twice_is_shown_twice() {
    let mut tab = tab(numbered(200).chain(["0007.txt".to_owned()]));
    tab.selected_paths = ["/folder/0007.txt".to_owned()].into();
    assert_eq!(shown(&tab).len(), 2);
    assert_eq!(tab.position_of("/folder/0007.txt"), Some(7));
}

#[test]
fn positions_follow_the_list_shown() {
    let mut tab = tab(numbered(200));
    assert_eq!(tab.position_of("/folder/0150.txt"), Some(150));
    assert_eq!(tab.position_of("/folder/gone.txt"), None);
    tab.filter_name = "015".into();
    tab.update_cache();
    assert_eq!(tab.position_of("/folder/0150.txt"), Some(1));
    assert_eq!(tab.position_of("/folder/0002.txt"), None);
    // Changed in place, the list is another one.
    Arc::make_mut(&mut tab.cached_filtered_files).remove(0);
    assert_eq!(tab.position_of("/folder/0150.txt"), Some(0));
}
