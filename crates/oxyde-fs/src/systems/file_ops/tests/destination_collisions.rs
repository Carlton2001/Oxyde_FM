//! Items of one name in a transfer: nothing is asked, and each of them arrives.
use super::kept_both::{plant, planted, tree};
use super::*;

fn assert_no_effects(op: &Arc<Mutex<FileOperation>>) {
    let op = op.lock().unwrap();
    assert!(op.created_files.is_empty() && op.created_dirs.is_empty());
    assert!(op.moved_files.is_empty() && op.moved_dirs.is_empty());
    assert!(op.copied_files.is_empty() && op.overwritten_files.is_empty());
    assert_eq!(op.processed_files, 0);
}

/// Transfers `sources` to `to`, all below `root`, each conflict of `replaced` to be replaced.
fn transferred(
    root: &Path,
    sources: &[&str],
    replaced: &[&str],
    is_move: bool,
    turbo: bool,
) -> Arc<Mutex<FileOperation>> {
    let below = |name: &&str| {
        name.split('/')
            .fold(root.to_path_buf(), |at, it| at.join(it))
    };
    let sources: Vec<_> = sources.iter().map(below).collect();
    let decided = replaced.iter().map(|name| {
        let source = below(name).to_string_lossy().into_owned();
        (source, ConflictAction::Replace)
    });
    let kind = match is_move {
        true => FileOpType::Move,
        false => FileOpType::Copy,
    };
    let to = Some(root.join("to"));
    let mut operation = FileOperation::new(kind, sources.clone(), to.clone(), None);
    operation.set_turbo(turbo);
    let op = Arc::new(Mutex::new(operation));
    FileOperationManager::perform_copy(&op, sources, to, is_move, Some(decided.collect())).unwrap();
    op
}

/// What `transferred` leaves of `sources`, once they arrived.
fn stays(root: &Path, sources: &[(&str, &str)], is_move: bool) {
    for (name, content) in sources {
        let source = std::fs::read_to_string(root.join(name));
        assert_eq!(source.ok().as_deref(), (!is_move).then_some(*content));
    }
}

#[test]
fn files_of_one_name_all_arrive_and_the_later_ones_are_numbered() {
    let items = [("a/report.txt", "A"), ("b/report.txt", "B")];
    for case in 0..16 {
        let [is_move, existing, reverse, turbo] = [1, 2, 4, 8].map(|bit| case & bit != 0);
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        plant(root, &items);
        plant(root, &[("to/", "")]);
        if existing {
            plant(root, &[("to/report.txt", "old")]);
        }
        let mut sources = ["a/report.txt", "b/report.txt"];
        if reverse {
            sources.reverse();
        }
        let op = transferred(root, &sources, &sources, is_move, turbo);
        let [first, second] = if reverse { ["B", "A"] } else { ["A", "B"] };
        let arrived = [("report.txt", first), ("report (2).txt", second)];
        assert_eq!(tree(&root.join("to")), planted(&arrived));
        stays(root, &items, is_move);
        assert_eq!(op.lock().unwrap().processed_files, 2);
    }
}

#[test]
fn files_of_one_name_in_merged_folders_all_arrive() {
    let items = [
        ("a/folder/nested/report.txt", "first"),
        ("a/folder/new-empty/", ""),
        ("b/folder/nested/report.txt", "second"),
        ("b/folder/nested/report (2).txt", "third"),
        ("to/folder/nested/report.txt", "old"),
    ];
    let sources = ["a/folder", "b/folder"];
    let [first, second] = sources.map(|name| format!("{name}/nested/report.txt"));
    for is_move in [false, true] {
        let root = tempfile::tempdir().unwrap();
        plant(root.path(), &items);
        let replaced = [sources[0], sources[1], &first, &second];
        let op = transferred(root.path(), &sources, &replaced, is_move, false);
        assert_eq!(
            op.lock().unwrap().item_states(),
            [ItemOutcome::Completed; 2]
        );
        let arrived = [
            ("folder/nested/report.txt", "first"),
            ("folder/nested/report (3).txt", "second"),
            ("folder/nested/report (2).txt", "third"),
            ("folder/new-empty/", ""),
        ];
        assert_eq!(tree(&root.path().join("to")), planted(&arrived));
        stays(root.path(), &[items[0], items[2], items[3]], is_move);
        assert_eq!(root.path().join("a/folder").exists(), !is_move);
    }
}

#[test]
fn distinct_files_in_merged_directories_are_still_transferred() {
    for is_move in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("a/folder");
        let second = root.path().join("b/folder");
        let target = root.path().join("target");
        for path in [
            first.join("nested/empty"),
            second.join("nested"),
            target.clone(),
        ] {
            std::fs::create_dir_all(path).unwrap();
        }
        std::fs::write(first.join("nested/first.txt"), b"first").unwrap();
        std::fs::write(second.join("nested/second.txt"), b"second").unwrap();
        let op = operation();
        FileOperationManager::perform_copy(
            &op,
            vec![first.clone(), second.clone()],
            Some(target.clone()),
            is_move,
            None,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(target.join("folder/nested/first.txt")).unwrap(),
            b"first"
        );
        assert_eq!(
            std::fs::read(target.join("folder/nested/second.txt")).unwrap(),
            b"second"
        );
        assert!(target.join("folder/nested/empty").is_dir());
        assert_eq!(first.exists(), !is_move);
        assert_eq!(second.exists(), !is_move);
    }
}

#[test]
fn explicit_skip_does_not_reserve_an_output_against_the_other_source() {
    for is_move in [false, true] {
        let root = tempfile::tempdir().unwrap();
        for name in ["a", "b", "target"] {
            std::fs::create_dir(root.path().join(name)).unwrap();
        }
        let first = root.path().join("a/report.txt");
        let second = root.path().join("b/report.txt");
        let target = root.path().join("target");
        std::fs::write(&first, b"skip").unwrap();
        std::fs::write(&second, b"transfer").unwrap();
        std::fs::write(target.join("report.txt"), b"old").unwrap();
        let resolutions = HashMap::from([
            (first.to_string_lossy().into_owned(), ConflictAction::Skip),
            (
                second.to_string_lossy().into_owned(),
                ConflictAction::Replace,
            ),
        ]);
        FileOperationManager::perform_copy(
            &operation(),
            vec![first.clone(), second.clone()],
            Some(target.clone()),
            is_move,
            Some(resolutions),
        )
        .unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), b"skip");
        assert_eq!(
            std::fs::read(target.join("report.txt")).unwrap(),
            b"transfer"
        );
        assert_eq!(second.exists(), !is_move);
    }
}

#[test]
fn a_file_and_a_folder_of_one_name_both_arrive() {
    let items = [("a/shared.d", "file"), ("b/shared.d/child", "child")];
    for is_move in [false, true] {
        for reverse in [false, true] {
            let root = tempfile::tempdir().unwrap();
            plant(root.path(), &items);
            plant(root.path(), &[("to/", "")]);
            let mut sources = ["a/shared.d", "b/shared.d"];
            if reverse {
                sources.reverse();
            }
            transferred(root.path(), &sources, &[], is_move, false);
            let arrived = match reverse {
                false => [("shared.d", "file"), ("shared.d (2)/child", "child")],
                true => [("shared (2).d", "file"), ("shared.d/child", "child")],
            };
            assert_eq!(tree(&root.path().join("to")), planted(&arrived));
            stays(root.path(), &items, is_move);
        }
    }
}

#[cfg(target_os = "windows")]
#[test]
fn names_that_windows_takes_for_one_are_told_apart() {
    for (left, right, second) in [
        ("Report.txt", "report.txt", "report (2).txt"),
        ("École.txt", "école.txt", "école (2).txt"),
    ] {
        for existing in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let sources = [format!("a/{left}"), format!("b/{right}")];
            let sources = [sources[0].as_str(), sources[1].as_str()];
            let items = [(sources[0], "first"), (sources[1], "second")];
            plant(root.path(), &items);
            plant(root.path(), &[("to/", "")]);
            if existing {
                std::fs::write(root.path().join("to").join(left), "old").unwrap();
            }
            transferred(root.path(), &sources, &sources, true, false);
            let arrived = [(left, "first"), (second, "second")];
            assert_eq!(tree(&root.path().join("to")), planted(&arrived));
            stays(root.path(), &items, true);
        }
    }
}

#[test]
fn undo_and_redo_follow_the_items_of_one_name() {
    let items = [
        ("from/a/x.txt", "one"),
        ("from/b/x.txt", "two"),
        ("from/a/d/y", "one"),
        ("from/b/d/y", "two"),
    ];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let root = tempfile::tempdir().unwrap();
        plant(root.path(), &items);
        plant(root.path(), &[("to/", "")]);
        let before = tree(root.path());
        let sources = ["a/x.txt", "b/x.txt", "a/d", "b/d"];
        let sources = sources.map(|name| root.path().join("from").join(name));
        let to = Some(root.path().join("to"));
        let op = FileOperation::new(kind, sources.to_vec(), to, None);
        let op = Arc::new(Mutex::new(op));
        let history = Arc::new(HistoryManager::new());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let run = FileOperationManager::execute_operation(history.clone(), op.clone());
        runtime.block_on(run);
        assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
        let arrived = [
            ("x.txt", "one"),
            ("x (2).txt", "two"),
            ("d/y", "one"),
            ("d/y (2)", "two"),
        ];
        assert_eq!(tree(&root.path().join("to")), planted(&arrived));
        let after = tree(root.path());
        for _ in 0..2 {
            let undo = crate::commands::ops::undo_last_action(&history);
            runtime.block_on(undo).unwrap();
            assert_eq!(tree(root.path()), before);
            let redo = crate::commands::ops::redo_last_action(&history);
            runtime.block_on(redo).unwrap();
            assert_eq!(tree(root.path()), after);
        }
    }
}

#[test]
fn a_transfer_refused_never_adds_an_undo_entry() {
    let root = tempfile::tempdir().unwrap();
    let items = [("d/new", "new"), ("d/late", "new"), ("to/d/late", "old")];
    plant(root.path(), &items);
    let source = root.path().join("d");
    let decided = (
        source.to_string_lossy().into_owned(),
        ConflictAction::Replace,
    );
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        vec![source],
        Some(root.path().join("to")),
        Some(HashMap::from([decided])),
    )));
    let history = Arc::new(HistoryManager::new());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let run = FileOperationManager::execute_operation(history.clone(), op.clone());
    runtime.block_on(run);
    let refused = crate::models::error::DESTINATION_CHANGED;
    assert!(matches!(&op.lock().unwrap().status, OpStatus::Error(error) if error == refused));
    let state = history.get_state();
    assert!(state.undo_stack.is_empty() && state.redo_stack.is_empty());
    assert_eq!(tree(root.path()), planted(&items));
    assert_no_effects(&op);
}
