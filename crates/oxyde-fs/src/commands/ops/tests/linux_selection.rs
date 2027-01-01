use super::{select_keyed, still_there};
use crate::models::error::TrashRestoreIssue;

fn keyed(content: &str, original: &str) -> (String, trash::TrashItem) {
    let original = std::path::Path::new(original);
    (
        content.into(),
        trash::TrashItem {
            id: format!("{content}.trashinfo").into(),
            name: original.file_name().unwrap().into(),
            original_parent: original.parent().unwrap().into(),
            time_deleted: 0,
        },
    )
}

fn listing() -> Vec<(String, trash::TrashItem)> {
    vec![
        keyed("/t/files/Rapport.txt", "/home/u/Rapport.txt"),
        keyed("/t/files/rapport.txt", "/home/u/rapport.txt"),
        keyed("/t/files/note.txt", "/home/u/a/note.txt"),
        keyed("/t/files/note.2.txt", "/home/u/a/note.txt"),
    ]
}

#[test]
fn content_paths_match_exactly_without_case_folding() {
    let (selected, failures) = select_keyed(
        listing(),
        vec!["/t/files/rapport.txt".into(), "/t/files/RAPPORT.TXT".into()],
    );
    assert_eq!(selected.len(), 1);
    assert_eq!(
        selected[0].original_path(),
        std::path::Path::new("/home/u/rapport.txt")
    );
    assert_eq!(
        failures,
        vec![(
            "/t/files/RAPPORT.TXT".into(),
            TrashRestoreIssue::Unavailable
        )]
    );
}

#[test]
fn emptying_takes_the_items_counted_that_are_still_there_and_no_other() {
    let counted = ["/t/files/note.txt", "/t/files/gone", "/home/u/Rapport.txt"];
    let items = still_there(listing(), counted.map(String::from).into());
    let ids: Vec<_> = items.iter().map(|item| item.id.as_os_str()).collect();
    assert_eq!(ids, ["/t/files/note.txt.trashinfo"]);
}

#[test]
fn undo_selects_by_original_path_only_when_one_item_came_from_there() {
    let (selected, failures) = select_keyed(
        listing(),
        vec!["/home/u/Rapport.txt".into(), "/home/u/a/note.txt".into()],
    );
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].id, "/t/files/Rapport.txt.trashinfo");
    assert_eq!(
        failures,
        vec![("/home/u/a/note.txt".into(), TrashRestoreIssue::Ambiguous)]
    );
}

#[test]
fn an_item_requested_under_both_paths_is_selected_once() {
    let (selected, failures) = select_keyed(
        listing(),
        vec!["/home/u/Rapport.txt".into(), "/t/files/Rapport.txt".into()],
    );
    assert_eq!(selected.len(), 1);
    assert!(failures.is_empty());
}

#[test]
fn an_original_name_that_is_not_utf8_is_not_confused_with_its_lookalike() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let invalid = std::path::Path::new(OsStr::from_bytes(b"/home/u/a\xffb"));
    let item = |id: &str, original: &std::path::Path| trash::TrashItem {
        id: id.into(),
        name: original.file_name().unwrap().into(),
        original_parent: original.parent().unwrap().into(),
        time_deleted: 0,
    };
    let listing = vec![
        (
            "/t/files/1".to_owned(),
            item("/t/info/1.trashinfo", invalid),
        ),
        (
            "/t/files/2".to_owned(),
            item(
                "/t/info/2.trashinfo",
                std::path::Path::new("/home/u/a\u{FFFD}b"),
            ),
        ),
    ];
    let (selected, failures) =
        select_keyed(listing, vec![crate::utils::path_text::encode(invalid)]);
    assert!(failures.is_empty());
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].original_path(), invalid);
}
