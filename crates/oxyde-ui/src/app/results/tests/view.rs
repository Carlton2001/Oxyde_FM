use super::*;
use crate::app::search::search_path;
use crate::workspace::{FileUpdate, SizeRange};

fn entry(path: &str, is_dir: bool, size: u64) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: format!("/home/me/{path}"),
        is_dir,
        size,
        ..Default::default()
    }
}

/// A quick search of `/home/me` that found four files and a folder.
fn tab() -> TabState {
    let mut tab = TabState::new("tab".into(), search_path("/home/me", "invoice"));
    tab.start_results("/home/me", Asked::default());
    let files = vec![
        entry("invoice.txt", false, 10),
        entry("work/2025/invoice.pdf", false, 20),
        entry("work/2026/invoice.pdf", false, 30),
        entry("old/invoices/invoice.pdf", false, 40),
        entry("old/invoices", true, 0),
    ];
    prepare(&mut tab, FileUpdate::Append(files.into()));
    tab
}

fn prepare(tab: &mut TabState, update: FileUpdate) {
    let prepared = tab.preparation(update).calculate();
    assert!(tab.apply_preparation(prepared));
}

/// What the list shows once `change` is made, from the folder searched.
fn shown(tab: &mut TabState, change: impl FnOnce(&mut TabState)) -> Vec<String> {
    change(tab);
    prepare(tab, FileUpdate::Current);
    let mut shown: Vec<_> = tab
        .filtered_files()
        .iter()
        .map(|file| file.path.trim_start_matches("/home/me/").to_owned())
        .collect();
    shown.sort();
    shown
}

fn text(text: &str) -> impl FnOnce(&mut TabState) + '_ {
    move |tab| tab.results_mut().unwrap().text = text.into()
}

fn counts(tab: &TabState) -> Vec<(&str, usize)> {
    let folders = &tab.folder_tree().unwrap().folders;
    folders
        .iter()
        .map(|folder| (folder.path.as_str(), folder.count))
        .collect()
}

#[test]
fn the_text_is_found_in_names_and_in_paths_from_the_folder_searched() {
    let mut tab = tab();
    assert_eq!(shown(&mut tab, text(" WORK/ ")).len(), 2);
    assert_eq!(shown(&mut tab, text("*.txt")), ["invoice.txt"]);
    // What holds the searched folder is the same for all: it tells nothing.
    assert!(shown(&mut tab, text("home")).is_empty());
    assert!(tab.is_filtered());
    assert_eq!(shown(&mut tab, text("  ")).len(), 5);
    assert!(!tab.is_filtered());
}

#[test]
fn a_folder_left_out_hides_what_it_holds_and_itself() {
    let mut tab = tab();
    let without = shown(&mut tab, |tab| {
        let tree = tab.folder_tree_mut().unwrap();
        tree.open = true;
        tree.toggle_ignored("old/invoices");
    });
    assert_eq!(
        without,
        [
            "invoice.txt",
            "work/2025/invoice.pdf",
            "work/2026/invoice.pdf"
        ]
    );
    assert!(tab.is_filtered());
    // The tree counts it still, to be taken back, among what the other filters keep.
    let all = [
        ("old", 2),
        ("old/invoices", 2),
        ("work", 2),
        ("work/2025", 1),
        ("work/2026", 1),
    ];
    assert_eq!(counts(&tab), all);
    shown(&mut tab, |tab| {
        tab.set_size_range(SizeRange {
            min: Some(30),
            max: None,
        })
    });
    assert_eq!(
        counts(&tab),
        [
            ("old", 1),
            ("old/invoices", 1),
            ("work", 1),
            ("work/2026", 1)
        ]
    );
}

#[test]
fn results_found_meanwhile_are_filtered_and_counted_too() {
    let mut tab = tab();
    shown(&mut tab, |tab| {
        let tree = tab.folder_tree_mut().unwrap();
        tree.open = true;
        tree.toggle_ignored("work");
    });
    let more = vec![
        entry("work/invoice.doc", false, 1),
        entry("new/invoice.doc", false, 1),
    ];
    prepare(&mut tab, FileUpdate::Append(more.into()));
    assert_eq!(tab.files.len(), 7);
    assert_eq!(tab.filtered_files().len(), 4);
    assert_eq!(counts(&tab)[0], ("work", 3));
    assert!(counts(&tab).contains(&("new", 1)));
}

#[test]
fn the_location_filter_reads_what_its_column_shows() {
    let mut tab = tab();
    let found = shown(&mut tab, |tab| tab.filter_original_location = "WORK".into());
    assert_eq!(found.len(), 2);
    let above = shown(&mut tab, |tab| tab.filter_original_location = "home".into());
    assert!(above.is_empty());
    let i18n = crate::i18n::I18n::default();
    let folders = tab.result_folders().unwrap();
    assert_eq!(folders.of("/home/me/work/2025/x", &i18n), "work/2025");
    assert_eq!(folders.of("/home/me/x", &i18n), "(dossier de départ)");
}

#[test]
fn the_same_search_keeps_its_filters_and_another_starts_without() {
    let mut tab = tab();
    text("work")(&mut tab);
    tab.start_results("/home/me", Asked::default());
    assert_eq!(tab.results().unwrap().text(), "work");
    tab.path = search_path("/home/me", "invoices");
    // Until it starts, nothing of the other search applies.
    assert!(tab.results().is_none() && !tab.is_filtered());
    tab.start_results("/home/me", Asked::default());
    assert_eq!(tab.results().unwrap().text(), "");
}

#[test]
fn everything_asked_for_once_holds_for_the_same_search_only() {
    let mut tab = tab();
    assert!(!tab.results().unwrap().unlimited);
    tab.results_mut().unwrap().unlimited = true;
    // Searched again, as when hidden files are shown.
    tab.start_results("/home/me", Asked::default());
    assert!(tab.results().unwrap().unlimited);
    tab.path = search_path("/home/me", "invoices");
    tab.start_results("/home/me", Asked::default());
    assert!(!tab.results().unwrap().unlimited);
}

#[test]
fn the_text_filter_takes_brackets_as_they_are() {
    let mut tab = tab();
    let files = vec![
        entry("Film [2024].mkv", false, 10),
        entry("Film 2.mkv", false, 10),
    ];
    prepare(&mut tab, FileUpdate::Append(files.into()));
    for pattern in ["film [2024]*", "*[2024]**"] {
        assert_eq!(shown(&mut tab, text(pattern)), ["Film [2024].mkv"]);
    }
}
