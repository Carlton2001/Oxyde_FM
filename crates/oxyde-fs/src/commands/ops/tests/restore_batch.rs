use super::*;

fn item(name: &str) -> trash::TrashItem {
    trash::TrashItem {
        id: format!("/bin/{name}").into(),
        name: name.into(),
        original_parent: "/original".into(),
        time_deleted: 0,
    }
}

#[test]
fn failures_before_and_during_restore_do_not_block_independent_items() {
    let items = vec![item("bad"), item("good"), item("last")];
    let paths = vec!["/bin/missing", "/bin/bad", "/bin/good", "/bin/last"];
    let mut visited = Vec::new();
    let report = restore_selected(
        items,
        paths.into_iter().map(String::from).collect(),
        |item| {
            visited.push(item.name.clone());
            if item.name == "bad" {
                Err("native failure".into())
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(visited.len(), 3);
    assert_eq!(report.restored.len(), 2);
    assert_eq!(report.failures.len(), 2);
}

#[test]
fn an_item_back_without_its_rights_is_restored_and_told() {
    let items = vec![item("bare"), item("good")];
    let paths = vec!["/bin/bare".into(), "/bin/good".into()];
    let report = restore_selected(items, paths, |item| {
        if item.name == "good" {
            return Ok(());
        }
        Err(TrashRestoreFailure {
            issue: TrashRestoreIssue::Rights,
            path: "bare".into(),
            detail: String::new(),
        }
        .to_string())
    });
    assert_eq!((report.restored.len(), report.failures.len()), (2, 0));
    assert_eq!(report.rights, report.restored[..1]);
}

#[test]
fn ambiguous_original_does_not_block_exact_ids_and_aliases_are_deduplicated() {
    let first = item("same");
    let mut second = first.clone();
    second.id = "/bin/other".into();
    let mut calls = 0;
    let report = restore_selected(
        vec![first, second],
        vec![
            "/original/same".into(),
            "/bin/same".into(),
            "/bin/same".into(),
            "/bin/other".into(),
        ],
        |_| {
            calls += 1;
            Ok(())
        },
    );
    assert_eq!(calls, 2);
    assert_eq!(report.failures.len(), 1);
}

#[test]
fn original_path_and_id_restore_only_once_in_either_order() {
    for paths in [
        vec!["/original/file", "/bin/file"],
        vec!["/bin/file", "/original/file"],
    ] {
        let mut calls = 0;
        let report = restore_selected(
            vec![item("file")],
            paths.into_iter().map(String::from).collect(),
            |_| {
                calls += 1;
                Ok(())
            },
        );
        assert_eq!(calls, 1);
        assert_eq!(report.restored.len(), 1);
        assert!(report.failures.is_empty());
    }
}

#[test]
fn requests_by_id_keep_only_their_entries_and_original_paths_keep_all() {
    let items = vec![item("first"), item("second"), item("third")];
    let by_id = requested_by_id(items.clone(), &["/bin/second".into(), "/BIN/second".into()]);
    assert_eq!(
        by_id
            .iter()
            .map(|item| item.name.clone())
            .collect::<Vec<_>>(),
        vec!["second"]
    );
    assert_eq!(
        requested_by_id(
            items.clone(),
            &["/bin/second".into(), "/original/first".into()]
        )
        .len(),
        3
    );
    assert_eq!(requested_by_id(items, &["/bin/missing".into()]).len(), 3);
}

#[test]
fn only_a_missing_right_an_administrator_has_is_offered_to_one() {
    use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
    let folder = tempfile::tempdir().unwrap();
    let mut item = item("kept.txt");
    item.original_parent = folder.path().into();
    let failure = |issue, code: i32| {
        let error = std::io::Error::from_raw_os_error(code);
        TrashRestoreFailure {
            issue,
            path: "kept.txt".into(),
            detail: format!("stage=rename_payload: {error}"),
        }
        .to_string()
    };
    let refused = failure(TrashRestoreIssue::Unavailable, 5);
    let offered = |item: &trash::TrashItem, error: &str, reach: bool| {
        ClosedItem::of(item, error, &|_| reach).is_some()
    };
    assert!(offered(&item, &refused, true));
    assert!(!offered(&item, &refused, false));
    // In use, then changed since it was selected.
    let in_use = failure(TrashRestoreIssue::Unavailable, 32);
    assert!(!offered(&item, &in_use, true));
    let changed = failure(TrashRestoreIssue::Changed, 5);
    assert!(!offered(&item, &changed, true));
    // Its name is taken: an administrator would replace nothing either.
    std::fs::write(folder.path().join("kept.txt"), b"another").unwrap();
    assert!(!offered(&item, &refused, true));
}
