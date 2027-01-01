use super::*;
use crate::date_groups::GroupMode;
use crate::workspace::{new_tab_id, FileFilters};
use oxyde_platform_api::models::{DuplicateContent, DuplicateMember};

pub(super) fn entry(path: &str, group: u32) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        size: 10 * u64::from(group + 1),
        duplicate: Some(DuplicateMember {
            group,
            part: 0,
            content: DuplicateContent::NotCompared,
        }),
        ..Default::default()
    }
}

/// A group of files of these sizes, for the parts that show one.
pub(crate) fn test_group(sizes: &[u64], content: DuplicateContent) -> Group {
    let files = sizes.iter().enumerate().map(|(index, size)| FileEntry {
        size: *size,
        duplicate: Some(DuplicateMember {
            content,
            ..Default::default()
        }),
        ..entry(&format!("{index}/x"), 0)
    });
    Listing::new(files.collect(), &[]).groups.remove(0)
}

/// A tab whose search, by `options`, found `entries`.
pub(super) fn tab(entries: Vec<FileEntry>, options: DuplicateSearchOptions) -> TabState {
    let path = duplicates_path(&["root".into()], options);
    let mut tab = TabState::new(new_tab_id(), path.clone());
    let (mut results, _) = DuplicateResults::searching(path, options);
    results.stage = Stage::Found {
        files: Arc::new(entries.iter().filter_map(FoundFile::of).collect()),
        unreadable: 0,
        online_only: 0,
    };
    results.view.listing = Arc::new(Listing::new(entries, &["root".into()]));
    tab.duplicates = Some(results);
    filter(&mut tab);
    tab
}

/// Filters and sorts the groups of `tab` as its refresh does.
pub(super) fn filter(tab: &mut TabState) {
    let (filters, text) = (FileFilters::from_tab(tab), tab.search_text.clone());
    let view = &mut tab.duplicates.as_mut().unwrap().view;
    view.filters = filters;
    view.text = text;
    let today = chrono::Local::now().date_naive();
    let shown = view.listing.shown(&view.criteria(), today);
    view.show(shown);
}

fn two_groups() -> TabState {
    tab(
        vec![
            entry("a/photo.jpg", 0),
            entry("b/photo.jpg", 0),
            entry("a/notes.txt", 1),
            entry("c/notes.txt", 1),
        ],
        DuplicateSearchOptions {
            by_name: true,
            ..Default::default()
        },
    )
}

fn shown(tab: &TabState) -> Vec<&str> {
    let shown = &tab.duplicate_groups().unwrap().shown;
    let mut names: Vec<_> = shown
        .groups
        .iter()
        .map(|index| shown.listing.groups[*index].name.as_str())
        .collect();
    names.sort();
    names
}

fn known(tab: &TabState) -> Vec<&str> {
    let found = tab.shown_duplicates().unwrap().found().unwrap();
    found.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn the_copies_of_a_group_are_not_grouped_further() {
    let mut tab = two_groups();
    tab.group_mode = GroupMode::Type;
    assert_eq!(tab.grouping(), GroupMode::None);
    // Elsewhere, the choice made before comes back.
    tab.path = "folder".into();
    assert_eq!(tab.grouping(), GroupMode::Type);
}

#[test]
fn the_filters_of_the_tab_choose_groups_and_leave_the_copies_listed() {
    let mut tab = two_groups();
    tab.files = vec![entry("a/photo.jpg", 0), entry("b/photo.jpg", 0)].into();
    tab.search_text = "c/".into();
    tab.update_cache();
    filter(&mut tab);
    assert_eq!(shown(&tab), ["notes.txt"]);
    assert_eq!(tab.filtered_files().len(), 2);
    tab.search_text.clear();
    tab.filter_types = [crate::components::file_list::file_type_label(&entry(
        "x.jpg", 0,
    ))]
    .into();
    tab.update_cache();
    filter(&mut tab);
    assert_eq!(shown(&tab), ["photo.jpg"]);
    assert_eq!(tab.filtered_files().len(), 2);
    // The panel of a filter counts among everything found.
    assert!(tab.column_filter_flags().types);
    let mut seen = 0;
    tab.visit_all_faceted(
        crate::workspace::FilterColumn::Type,
        chrono::Local::now().date_naive(),
        |_, _| seen += 1,
    );
    assert_eq!(seen, 4);
}

#[test]
fn results_are_kept_but_not_shown_while_the_tab_is_elsewhere() {
    let mut tab = two_groups();
    let path = std::mem::replace(&mut tab.path, "folder".into());
    assert!(tab.shown_duplicates().is_none());
    assert!(!tab.is_duplicates());
    tab.path = path;
    assert_eq!(known(&tab).len(), 4);
    // Another search in the same tab does not show them either.
    tab.path = duplicates_path(&["other".into()], Default::default());
    assert!(tab.shown_duplicates().is_none());
}

#[test]
fn a_renamed_file_stays_a_copy_unless_names_are_compared() {
    let mut by_name = two_groups();
    by_name.follow_renamed_item("a/photo.jpg", "a/other.jpg");
    assert!(!known(&by_name).contains(&"a/other.jpg"));

    let mut by_size = tab(
        vec![entry("a/photo.jpg", 0), entry("b/photo.jpg", 0)],
        DuplicateSearchOptions {
            by_size: true,
            ..Default::default()
        },
    );
    by_size.follow_renamed_item("a/photo.jpg", "a/other.jpg");
    // Its former name too, should the renaming be undone.
    assert_eq!(
        known(&by_size),
        ["a/photo.jpg", "b/photo.jpg", "a/other.jpg"]
    );
    by_size.follow_renamed_item("a/other.jpg", "a/photo.jpg");
    assert_eq!(known(&by_size).len(), 3);
}

#[test]
fn a_batch_of_renames_is_followed_in_its_order() {
    let mut by_size = tab(
        vec![entry("a/photo.jpg", 0), entry("b/photo.jpg", 0)],
        DuplicateSearchOptions {
            by_size: true,
            ..Default::default()
        },
    );
    let pair = |from: &str, to: &str| (from.to_owned(), to.to_owned());
    // The second rename moves what the first one listed, the last one something else.
    by_size.follow_renamed_items(&[
        pair("a/photo.jpg", "a/other.jpg"),
        pair("a/other.jpg", "a/third.jpg"),
        pair("c/photo.jpg", "c/other.jpg"),
    ]);
    assert_eq!(
        known(&by_size),
        ["a/photo.jpg", "b/photo.jpg", "a/other.jpg", "a/third.jpg"]
    );
}

#[test]
fn another_tab_takes_finished_results_only() {
    let tab = two_groups();
    let copied = tab.duplicates.as_ref().unwrap().for_another_tab().unwrap();
    let copied = copied.view.shown;
    assert_eq!((copied.groups.len(), copied.files), (2, 4));
    let (searching, _) = DuplicateResults::searching(tab.path.clone(), Default::default());
    assert!(searching.for_another_tab().is_none());
}

#[test]
fn an_empty_list_tells_a_stopped_search_from_one_without_duplicates() {
    let mut tab = tab(Vec::new(), Default::default());
    assert_eq!(tab.no_duplicates_message(), Message::DuplicateEmpty);
    tab.duplicates.as_mut().unwrap().stage = Stage::Stopped;
    assert_eq!(tab.no_duplicates_message(), Message::ResultsStopped);
}

#[test]
fn leaving_the_tab_cancels_its_search() {
    let mut tab = TabState::new(new_tab_id(), "folder".into());
    let token = Arc::new(AtomicBool::new(false));
    tab.duplicates_token(token.clone(), true);
    assert!(!token.load(Ordering::Relaxed));
    tab.quick_search = None;
    assert!(token.load(Ordering::Relaxed));
}

#[test]
fn another_case_of_its_name_makes_no_second_copy_of_a_file() {
    for by_name in [false, true] {
        let mut tab = tab(
            vec![entry("a/photo.jpg", 0), entry("b/photo.jpg", 0)],
            DuplicateSearchOptions {
                by_name,
                by_size: true,
                ..Default::default()
            },
        );
        tab.follow_renamed_item("a/photo.jpg", "a/Photo.jpg");
        let known = known(&tab);
        assert!(known.contains(&"a/Photo.jpg"));
        // Elsewhere the former name is another file's, kept for the renaming to be undone.
        assert_eq!(known.len(), if cfg!(windows) { 2 } else { 3 });
    }
}
