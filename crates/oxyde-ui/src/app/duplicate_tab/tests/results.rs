use super::*;
use crate::date_groups::{GroupKey, GroupMode};
use crate::workspace::new_tab_id;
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

/// A tab whose search, by `options`, found `entries`.
pub(super) fn tab(entries: Vec<FileEntry>, options: DuplicateSearchOptions) -> TabState {
    let path = duplicates_path(&["root".into()], options);
    let mut tab = TabState::new(new_tab_id(), path.clone());
    let (mut results, _) = DuplicateResults::searching(path, options);
    results.stage = Stage::Found {
        files: Arc::new(entries.iter().filter_map(FoundFile::of).collect()),
        unreadable: 0,
    };
    results.count(&entries);
    tab.duplicates = Some(results);
    tab.files = entries.into();
    tab.update_cache();
    tab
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
    tab.filtered_files()
        .iter()
        .map(|file| file.path.as_str())
        .collect()
}

fn known(tab: &TabState) -> Vec<&str> {
    let found = tab.shown_duplicates().unwrap().found().unwrap();
    found.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn a_duplicates_tab_has_its_own_groups_and_no_others() {
    let mut tab = two_groups();
    tab.group_mode = GroupMode::Type;
    assert_eq!(tab.grouping(), GroupMode::Duplicates);
    assert!(tab.available_groupings().is_empty());
    let presentation = tab.presentation(None, 1);
    assert_eq!(
        presentation.groups.keys().collect::<Vec<_>>(),
        [
            &GroupKey::Duplicate { group: 0, part: 0 },
            &GroupKey::Duplicate { group: 1, part: 0 }
        ]
    );
    // Elsewhere, the choice made before comes back.
    tab.path = "folder".into();
    assert_eq!(tab.grouping(), GroupMode::Type);
    assert!(!tab.available_groupings().contains(&GroupMode::Duplicates));
    tab.group_mode = GroupMode::Duplicates;
    assert_eq!(tab.grouping(), GroupMode::None);
}

#[test]
fn filters_keep_the_groups_whole() {
    let mut tab = two_groups();
    tab.search_text = "c/".into();
    tab.update_cache();
    assert_eq!(shown(&tab), ["a/notes.txt", "c/notes.txt"]);
    tab.search_text = "PHOTO".into();
    tab.update_cache();
    assert_eq!(shown(&tab), ["a/photo.jpg", "b/photo.jpg"]);
    tab.search_text = "nothing".into();
    tab.update_cache();
    assert!(shown(&tab).is_empty());
    tab.search_text.clear();
    tab.filter_original_location = "b".into();
    tab.update_cache();
    assert_eq!(shown(&tab), ["a/photo.jpg", "b/photo.jpg"]);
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
fn another_tab_takes_finished_results_only() {
    let tab = two_groups();
    let copied = tab.duplicates.as_ref().unwrap().for_another_tab().unwrap();
    assert_eq!((copied.groups, copied.files), (2, 4));
    let (searching, _) = DuplicateResults::searching(tab.path.clone(), Default::default());
    assert!(searching.for_another_tab().is_none());
}

#[test]
fn an_empty_list_tells_a_stopped_search_from_one_without_duplicates() {
    let mut tab = tab(Vec::new(), Default::default());
    assert_eq!(tab.no_duplicates_message(), Message::DuplicateEmpty);
    tab.duplicates.as_mut().unwrap().stage = Stage::Stopped;
    assert_eq!(tab.no_duplicates_message(), Message::DuplicateStopped);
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
