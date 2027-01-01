use super::*;
use crate::app::search::search_path;
use crate::workspace::SizeCategory;

const FOLDER: &str = "/home/me";

fn entry(path: &str) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        size: 5,
        ..Default::default()
    }
}

fn apply(tab: &mut TabState, update: FileUpdate) {
    let prepared = tab.preparation(update).calculate();
    assert!(tab.apply_preparation(prepared));
}

/// A search of the home folder under way, which found `files` so far.
fn searching(files: &[&str]) -> TabState {
    let mut tab = TabState::new("tab".into(), search_path(FOLDER, "invoice"));
    tab.quick_search = Some(QuickSearchState {
        root: FOLDER.into(),
        query: "invoice".into(),
        running: true,
        ..Default::default()
    });
    tab.start_results(FOLDER, Asked::default());
    let files: Vec<_> = files.iter().map(|path| entry(path)).collect();
    apply(&mut tab, FileUpdate::Append(files.into()));
    tab
}

fn found(files: &[&str]) -> TabState {
    let mut tab = searching(files);
    tab.quick_search.as_mut().unwrap().running = false;
    assert!(!tab.keep_found());
    tab
}

/// What opening another location does to a tab, for what matters here.
fn go(tab: &mut TabState, path: &str) {
    tab.leave_results();
    tab.path = path.into();
    tab.quick_search = None;
    tab.search_text.clear();
    tab.clear_files();
    tab.clear_column_filters();
    tab.selected_paths.clear();
    tab.selection_anchor = None;
}

fn known(tab: &TabState) -> Vec<&str> {
    let view = tab.results.as_ref().unwrap();
    let files = &view.found.as_ref().unwrap().files;
    files.iter().map(|file| file.path.as_str()).collect()
}

fn shown(tab: &TabState) -> Vec<&str> {
    let files = tab.filtered_files().iter();
    files.map(|file| file.path.as_str()).collect()
}

fn follow(tab: &mut TabState, from: &str, to: &str) {
    tab.follow_results(&HashMap::from([(from, to)]));
}

#[::core::prelude::v1::test]
fn a_tab_finds_its_results_as_it_left_them() {
    let (first, second) = ("/home/me/a/invoice.txt", "/home/me/b/invoice.pdf");
    let mut tab = found(&[first, second]);
    let search = tab.path.clone();
    tab.quick_search.as_mut().unwrap().limited = true;
    tab.keep_found();
    tab.results_mut().unwrap().text = "pdf".into();
    tab.filter_sizes.insert(SizeCategory::Minuscule);
    apply(&mut tab, FileUpdate::Current);
    assert_eq!(shown(&tab), [second]);
    tab.selected_paths.insert(second.into());
    tab.selection_anchor = Some(second.into());

    go(&mut tab, "/home/me/b");
    assert!(tab.results().is_none());
    assert!(!tab.is_filtered());
    // From folder to folder, they go on waiting.
    go(&mut tab, "/home/me");
    tab.path = search;
    tab.return_to_results();
    assert_eq!(shown(&tab), [second]);
    assert!(tab.is_filtered());
    assert!(tab.selected_paths.contains(second));
    assert_eq!(tab.selection_anchor.as_deref(), Some(second));
    assert_eq!(tab.search_text, "invoice");
    assert!(tab.quick_search.as_ref().unwrap().limited);
    assert!(matches!(tab.load_status, TabLoadStatus::Ready));
    // Read again without its first file, the search still knows it.
    let left = vec![entry(second)];
    apply(&mut tab, FileUpdate::Replace(left.into()));
    assert_eq!(known(&tab).len(), 2);
}

#[::core::prelude::v1::test]
fn a_search_left_before_its_end_keeps_nothing() {
    let mut tab = searching(&["/home/me/invoice.txt"]);
    assert!(tab.results_for_another_tab().is_none());
    let search = tab.path.clone();
    go(&mut tab, "/home/me");
    tab.path = search;
    assert!(tab.results().is_none());
}

#[::core::prelude::v1::test]
fn an_operation_ended_during_the_search_has_its_files_read_again() {
    let mut tab = searching(&["/home/me/invoice.txt"]);
    tab.results_mut().unwrap().outdated = true;
    assert!(tab.keep_found());
    assert!(!tab.keep_found());
}

#[::core::prelude::v1::test]
fn another_tab_lists_the_same_results_on_its_own() {
    let mut tab = found(&["/home/me/a/invoice.txt", "/home/me/b/invoice.pdf"]);
    tab.results_mut().unwrap().text = "pdf".into();
    apply(&mut tab, FileUpdate::Current);
    tab.selected_paths.insert("/home/me/b/invoice.pdf".into());
    let mut other = TabState::new("other".into(), tab.path.clone());
    other.results = tab.results_for_another_tab();
    other.return_to_results();
    assert_eq!(shown(&other), shown(&tab));
    assert!(other.selected_paths.is_empty());
    assert_eq!(other.results().unwrap().text(), "pdf");
}

#[::core::prelude::v1::test]
fn what_oxyde_renames_or_moves_stays_among_the_results() {
    let mut tab = found(&["/home/me/a/invoice.txt", "/home/me/b/invoice.pdf"]);
    follow(&mut tab, "/home/me/a/invoice.txt", "/home/me/a/paid.txt");
    assert_eq!(known(&tab)[2..], ["/home/me/a/paid.txt"]);
    let view = tab.results.as_ref().unwrap();
    assert_eq!(view.found.as_ref().unwrap().files[2].name, "paid.txt");
    // Undone or done again, the renaming adds nothing.
    follow(&mut tab, "/home/me/a/paid.txt", "/home/me/a/invoice.txt");
    follow(&mut tab, "/home/me/a/invoice.txt", "/home/me/a/paid.txt");
    assert_eq!(known(&tab).len(), 3);
    // With its folder, whichever location the tab shows.
    go(&mut tab, "/home/me");
    follow(&mut tab, "/home/me/b", "/home/me/archive/b");
    assert_eq!(known(&tab)[3..], ["/home/me/archive/b/invoice.pdf"]);
    // Out of the folder searched, or beside one of the same name, it is no result.
    follow(&mut tab, "/home/me/b/invoice.pdf", "/home/menu/invoice.pdf");
    follow(&mut tab, "/home/me/arch", "/home/me/other");
    assert_eq!(known(&tab).len(), 4);
}

#[::core::prelude::v1::test]
fn a_change_of_case_renames_in_place() {
    let mut tab = found(&["/home/me/invoice.txt"]);
    follow(&mut tab, "/home/me/invoice.txt", "/home/me/Invoice.txt");
    assert_eq!(known(&tab), ["/home/me/Invoice.txt"]);
}

#[::core::prelude::v1::test]
fn an_archive_moved_takes_what_was_found_in_it() {
    let mut tab = searching(&[]);
    let archive = "/home/me/papers.zip";
    let member = FileEntry {
        archive_path: Some(Arc::new(archive.into())),
        ..entry("/home/me/papers.zip/invoice.pdf")
    };
    let stamp = oxyde_platform_api::models::FileStamp {
        length: 9,
        modified: std::time::SystemTime::UNIX_EPOCH,
    };
    apply(&mut tab, FileUpdate::Append(vec![member].into()));
    let search = tab.quick_search.as_mut().unwrap();
    search.running = false;
    search.archives.insert(archive.into(), stamp.clone());
    tab.keep_found();
    follow(&mut tab, archive, "/home/me/old/papers.zip");
    assert_eq!(known(&tab)[1..], ["/home/me/old/papers.zip/invoice.pdf"]);
    let found = tab.results().unwrap().found.as_ref().unwrap();
    let moved = std::path::PathBuf::from("/home/me/old/papers.zip");
    assert_eq!(found.files[1].archive_path.as_deref(), Some(&moved));
    assert_eq!(found.search.archives.get(&moved), Some(&stamp));
}

#[::core::prelude::v1::test]
fn a_renamed_item_is_looked_for_in_its_folder_and_among_results() {
    let inside = "/home/me/a/invoice.txt";
    let mut tab = found(&[inside]);
    assert!(tab.can_list(inside));
    go(&mut tab, FOLDER);
    assert!(!tab.can_list(inside));
    go(&mut tab, "/home/me/a");
    assert!(tab.can_list(inside));
}

#[test]
fn a_move_elsewhere_leaves_the_results_alone() {
    let mut tab = found(&["/home/me/docs/invoice.txt"]);
    let files = tab
        .results
        .as_ref()
        .unwrap()
        .found
        .as_ref()
        .unwrap()
        .files
        .clone();
    tab.follow_results(&HashMap::from([("/srv/a", "/srv/b")]));
    let after = &tab.results.as_ref().unwrap().found.as_ref().unwrap().files;
    assert!(Arc::ptr_eq(&files, after));
    // A move that takes a result to another place of the folder searched is followed.
    tab.follow_results(&HashMap::from([("/home/me/docs", "/home/me/archive")]));
    assert!(known(&tab).contains(&"/home/me/archive/invoice.txt"));
}
