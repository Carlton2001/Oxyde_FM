use super::{arrange, Column, Item};
use crate::workspace::SortDirection;
use oxyde_fs::systems::file_ops::ItemOutcome;
use std::path::{Path, PathBuf};

fn rows(paths: &[&str]) -> Vec<Item> {
    paths
        .iter()
        .map(|path| Item::new(Path::new(path), None, false))
        .collect()
}

fn names(rows: &[Item], shown: &[usize]) -> Vec<String> {
    shown
        .iter()
        .map(|&index| rows[index].name.clone())
        .collect()
}

#[::core::prelude::v1::test]
fn names_sort_naturally_and_reverse() {
    let rows = rows(&["/a/f10", "/a/f2", "/a/F1"]);
    let up = arrange(&rows, "", Column::Name, SortDirection::Ascending, &[]);
    assert_eq!(names(&rows, &up), ["F1", "f2", "f10"]);
    let down = arrange(&rows, "", Column::Name, SortDirection::Descending, &[]);
    assert_eq!(names(&rows, &down), ["f10", "f2", "F1"]);
}

#[::core::prelude::v1::test]
fn filter_matches_the_whole_path() {
    let rows = rows(&["/photos/a.jpg", "/music/b.mp3", "/photos/c.png"]);
    let shown = arrange(&rows, "photos", Column::Name, SortDirection::Ascending, &[]);
    assert_eq!(names(&rows, &shown), ["a.jpg", "c.png"]);
}

#[::core::prelude::v1::test]
fn state_puts_running_and_failed_items_first() {
    let rows = rows(&["/a/done", "/a/failed", "/a/running"]);
    let outcomes = [
        ItemOutcome::Completed,
        ItemOutcome::Failed,
        ItemOutcome::InProgress,
    ];
    let shown = arrange(
        &rows,
        "",
        Column::State,
        SortDirection::Ascending,
        &outcomes,
    );
    assert_eq!(names(&rows, &shown), ["running", "failed", "done"]);
}

#[::core::prelude::v1::test]
fn location_groups_by_folder_then_name() {
    let rows = rows(&["/b/x", "/a/y", "/a/x"]);
    let shown = arrange(&rows, "", Column::Location, SortDirection::Ascending, &[]);
    assert_eq!(
        shown
            .iter()
            .map(|&index| rows[index].path.clone())
            .collect::<Vec<_>>(),
        [
            PathBuf::from("/a/x"),
            PathBuf::from("/a/y"),
            PathBuf::from("/b/x")
        ],
    );
}

#[::core::prelude::v1::test]
fn a_shared_folder_is_left_out_of_the_filter() {
    let rows: Vec<Item> = ["/tmp-1000/a10", "/tmp-1000/b"]
        .iter()
        .map(|path| Item::new(Path::new(path), None, true))
        .collect();
    let shown = arrange(&rows, "10", Column::Name, SortDirection::Ascending, &[]);
    assert_eq!(names(&rows, &shown), ["a10"]);
}

#[::core::prelude::v1::test]
fn the_toolbar_counts_each_state_once() {
    let counts = super::outcome::tally(&[
        ItemOutcome::Completed,
        ItemOutcome::Failed,
        ItemOutcome::Completed,
    ]);
    let completed = super::outcome::OUTCOMES
        .iter()
        .position(|&state| state == ItemOutcome::Completed)
        .unwrap();
    let failed = super::outcome::OUTCOMES
        .iter()
        .position(|&state| state == ItemOutcome::Failed)
        .unwrap();
    assert_eq!(
        (
            counts[completed],
            counts[failed],
            counts.iter().sum::<usize>()
        ),
        (2, 1, 3)
    );
}

#[cfg(windows)]
#[::core::prelude::v1::test]
fn a_renamed_copy_is_found_under_the_folder_as_listed() {
    let source = PathBuf::from(r"C:\a\rapport.txt");
    let planned = PathBuf::from(r"\?\C:\a\rapport - Copie.txt");
    let destinations = std::collections::HashMap::from([(source.clone(), planned)]);
    assert_eq!(
        super::moved_to(&destinations, Path::new(r"C:\a"), &source),
        Some(PathBuf::from(r"C:\a\rapport - Copie.txt"))
    );
    let other = PathBuf::from(r"C:\b\notes.txt");
    assert_eq!(
        super::moved_to(&destinations, Path::new(r"C:\a"), &other),
        Some(PathBuf::from(r"C:\a\notes.txt"))
    );
}

#[::core::prelude::v1::test]
fn names_sort_as_the_file_engine_sorts_them() {
    let paths = [
        "/b/a2",
        "/a/A2",
        "/a/a10",
        "/a/a2",
        "/a/\u{c9}t\u{e9}",
        "/a/\u{e9}t\u{e9}",
        "/",
    ];
    let rows = rows(&paths);
    let shown = arrange(&rows, "", Column::Name, SortDirection::Ascending, &[]);
    let mut expected: Vec<&Path> = paths.iter().map(Path::new).collect();
    expected.sort_by(|a, b| oxyde_fs::systems::file_ops::compare_names(a, b));
    let sorted: Vec<&Path> = shown.iter().map(|&index| &*rows[index].path).collect();
    assert_eq!(sorted, expected);
}
