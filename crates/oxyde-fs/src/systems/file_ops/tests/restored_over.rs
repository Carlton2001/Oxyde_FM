//! Items restored from the trash where others took their places.
use super::*;
use crate::commands::ops;
use crate::models::ConflictAction;
use crate::utils::path_text::encode;
use std::fs;
use std::path::Path;

/// Beside the trash of the user, which a rename reaches.
fn folder() -> tempfile::TempDir {
    #[cfg(windows)]
    return tempfile::tempdir().unwrap();
    #[cfg(not(windows))]
    {
        let data = dirs::data_dir().unwrap();
        fs::create_dir_all(&data).unwrap();
        tempfile::tempdir_in(data).unwrap()
    }
}

/// What the trash holds from `folder`, by name.
fn listed(folder: &Path) -> HashMap<String, String> {
    let listed = ops::list_trash().unwrap().into_iter();
    let from = listed.filter(|it| Path::new(&it.original_path).parent() == Some(folder));
    from.map(|it| (it.name, it.path)).collect()
}

#[::core::prelude::v1::test]
fn a_taken_place_is_asked_about_as_for_a_move() {
    let _turn = the_trash();
    let root = folder();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let path = |name: &str| root.path().join(name);
    let read = |name: &str| fs::read_to_string(path(name)).ok();
    let names = ["a.txt", "b.txt", "c.txt", "free.txt"];
    let items: Vec<_> = names.iter().map(|name| path(name)).collect();
    for item in &items {
        fs::write(item, "trashed").unwrap();
    }
    crate::platform::platform()
        .shell_delete(&items, true)
        .unwrap();
    for item in &items[..3] {
        fs::write(item, "new").unwrap();
    }
    let trash = listed(root.path());
    assert_eq!(trash.len(), 4);
    let contents = names.map(|name| trash[name].clone());

    let report = runtime
        .block_on(ops::restore_items_report(contents.to_vec()))
        .unwrap();
    assert_eq!(report.restored, [encode(&items[3])]);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let mut asked: Vec<_> = report.to_move.iter().map(|it| it.content.clone()).collect();
    asked.sort();
    let mut expected = contents[..3].to_vec();
    expected.sort();
    assert_eq!(asked, expected);
    let place = encode(root.path());
    assert!(report.to_move.iter().all(|it| it.folder == place));
    let conflicts = runtime
        .block_on(ops::check_conflicts(asked, place))
        .unwrap();
    assert_eq!(conflicts.len(), 3);

    let decisions = [
        (contents[0].clone(), ConflictAction::Replace),
        (contents[1].clone(), ConflictAction::KeepBoth),
        (contents[2].clone(), ConflictAction::Skip),
    ];
    let history = Arc::new(HistoryManager::new());
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        contents[..2].iter().map(PathBuf::from).collect(),
        Some(root.path().to_path_buf()),
        Some(decisions.into()),
    )));
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    let status = op.lock().unwrap().status.clone();
    let moved = ["a.txt", "b.txt", "b (2).txt", "c.txt"].map(read);
    let kept: Vec<_> = listed(root.path()).into_keys().collect();
    let undone = runtime.block_on(ops::undo_last_action(&history));
    let (back, names_back) = (
        ["a.txt", "b.txt", "b (2).txt"].map(read),
        listed(root.path()),
    );

    // Nothing of the test stays in the trash, whatever it found.
    for item in &items[..3] {
        // The one replaced is gone.
        let _ = fs::remove_file(item);
    }
    let left = names_back.values().cloned().collect();
    runtime.block_on(ops::restore_items(left)).unwrap();
    assert_eq!(status, OpStatus::Completed);
    let text = |text: &str| Some(text.to_string());
    assert_eq!(
        moved,
        [text("trashed"), text("new"), text("trashed"), text("new")]
    );
    assert_eq!(kept, ["c.txt"]);
    undone.unwrap();
    // What the user had replaced is not kept, as for any transfer.
    assert_eq!(back, [None, text("new"), None]);
    assert_eq!(names_back.len(), 3);
}
