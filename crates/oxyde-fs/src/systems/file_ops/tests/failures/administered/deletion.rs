//! What a deletion was refused, deleted by an administrator once the rest is gone.
use super::*;
use crate::models::error::DeleteBatchFailure;

fn deletes(kind: FileOpType, sources: Vec<PathBuf>, system: &Arc<System>) -> FileOperation {
    let mut operation = FileOperation::new(kind, sources, None, None);
    operation.agreement = Arc::new(Agreement::under(system.clone()));
    operation
}

fn left(run: &Run) -> DeleteBatchFailure {
    match &run.operation.status {
        OpStatus::Error(message) => DeleteBatchFailure::from_message(message).expect(message),
        status => panic!("{status:?}"),
    }
}

fn link(link: &Path, target: &Path) {
    #[cfg(windows)]
    crate::platform::windows_reparse_tests::junction(link, target);
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// The user's folder `tree`, brought whole into the closed one.
fn tree(files: &Files) -> PathBuf {
    let tree = files.mine("tree");
    fs::create_dir_all(tree.join("below/deep")).unwrap();
    for name in ["a", "b", "below/c", "below/deep/d"] {
        fs::write(tree.join(name), name).unwrap();
    }
    fs::create_dir(files.mine("target")).unwrap();
    fs::write(files.mine("target/kept"), "kept").unwrap();
    link(&tree.join("below/link"), &files.mine("target"));
    let there = files.there("tree");
    files.closed.opened(|| fs::rename(&tree, &there)).unwrap();
    there
}

#[test]
fn the_rest_goes_first_then_one_question_for_all_that_was_refused() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b", "c", "d"]);
    fs::write(files.mine("own"), "own").unwrap();
    let side = Arc::new(Side::new(&files.closed));
    let system = System::new(&files.closed, [Ok(side.clone())]);
    let mut sources: Vec<_> = ["a", "b", "c", "d"].map(|name| files.there(name)).into();
    sources.insert(1, files.mine("own"));
    let own = files.mine("own");
    let folder = files.closed.clone();
    let run = run(deletes(FileOpType::Delete, sources, &system), move |item| {
        assert_eq!(item.step, FailedStep::Deletion);
        assert!(item.administrator && !item.retry && !item.others && !item.skips_trash);
        assert_eq!((item.names.join(" "), item.count), ("a b c".into(), 4));
        assert!(!own.exists());
        assert_eq!(folder.names(), ["a", "b", "c", "d"]);
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!((run.asked.len(), system.asked(), side.changes()), (1, 1, 4));
    assert!(files.closed.names().is_empty());
    assert_eq!(run.operation.processed_files, 5);
    let outcomes = run.operation.item_states();
    assert!(outcomes.iter().all(|it| *it == ItemOutcome::Completed));
    assert!(run.history.get_state().undo_stack.is_empty());
    assert!(!run.operation.agreement.granted());
}

#[test]
fn what_an_administrator_deleted_is_counted_when_the_user_is_asked_again() {
    let files = Files::inside(&["a", "b", "c"]);
    let first = Side::new(&files.closed).with(|path| path.ends_with("c").then(lost));
    let second = Side::new(&files.closed);
    let system = System::new(&files.closed, [Ok(Arc::new(first)), Ok(Arc::new(second))]);
    let sources = ["a", "b", "c"].map(|name| files.there(name)).into();
    let operation = deletes(FileOpType::Delete, sources, &system).asking_about_failures();
    let operation = Arc::new(Mutex::new(operation));
    let work =
        || {
            let history = Arc::new(HistoryManager::new());
            tokio::runtime::Runtime::new().unwrap().block_on(
                FileOperationManager::execute_operation(history, operation.clone()),
            );
        };
    let mut counts = Vec::new();
    answering(&operation, work, |item| {
        counts.push((item.count, operation.lock().unwrap().processed_files));
        Some(AGREES)
    });
    assert_eq!(counts, [(3, 0), (1, 2)]);
    let operation = operation.lock().unwrap();
    assert_eq!(operation.status, OpStatus::Completed);
    assert_eq!(operation.processed_files, 3);
}

#[test]
fn a_folder_stays_whole_until_the_user_agrees_and_its_links_alone_go() {
    let files = Files::new(&[]);
    let tree = tree(&files);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let before = content(&tree);
    let folder = tree.clone();
    let run = run(
        deletes(FileOpType::Delete, vec![tree.clone()], &system),
        move |item| {
            assert_eq!(
                (item.names.as_slice(), item.count),
                (&["tree".into()][..], 1)
            );
            assert_eq!(content(&folder), before);
            Some(AGREES)
        },
    );
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert!(!tree.exists());
    assert_eq!(fs::read(files.mine("target/kept")).unwrap(), b"kept");
}

#[test]
fn refused_items_inside_a_folder_of_the_user_go_with_it() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let root = files.closed.root.path().to_path_buf();
    fs::create_dir(root.join("own")).unwrap();
    fs::write(root.join("own/free"), "free").unwrap();
    let folder = root.clone();
    let run = run(
        deletes(FileOpType::Delete, vec![root.clone()], &system),
        move |item| {
            let named = |name| {
                Path::new(folder.file_name().unwrap())
                    .join("closed")
                    .join(name)
            };
            let names: Vec<_> = item.names.iter().map(PathBuf::from).collect();
            assert_eq!((names, item.count), (vec![named("a"), named("b")], 2));
            assert!(!folder.join("own").exists());
            Some(AGREES)
        },
    );
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert!(!root.exists());
}

/// The folder that keeps it is not reported besides.
#[cfg(windows)]
#[test]
fn an_item_in_use_beside_those_refused_is_reported_once() {
    use std::os::windows::fs::OpenOptionsExt;
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let root = files.closed.root.path().to_path_buf();
    fs::write(root.join("used"), "used").unwrap();
    let used = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(root.join("used"))
        .unwrap();
    let run = run(
        deletes(FileOpType::Delete, vec![root.clone()], &system),
        |_| Some(AGREES),
    );
    drop(used);
    let left = left(&run);
    assert_eq!(left.failed, 1, "{:?}", left.names);
    assert!(root.join("used").exists() && !root.join("closed").exists());
}

#[test]
fn kept_by_the_user_nothing_is_reported() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b"]);
    fs::write(files.mine("own"), "own").unwrap();
    let tree = tree(&files);
    let system = System::new(&files.closed, []);
    let sources = vec![files.there("a"), tree.clone(), files.mine("own")];
    let before = content(&tree);
    let run = run(deletes(FileOpType::Delete, sources, &system), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert_eq!((run.asked.len(), system.asked()), (1, 0));
    assert_eq!(content(&tree), before);
    assert_eq!(files.closed.names(), ["a", "b", "tree"]);
    assert_eq!(
        run.operation.item_states()[1..],
        [ItemOutcome::NotProcessed, ItemOutcome::Completed]
    );
}

#[test]
fn stopped_during_the_question_nothing_goes() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b"]);
    let system = System::new(&files.closed, []);
    let sources = vec![files.there("a"), files.there("b")];
    let run = run(deletes(FileOpType::Delete, sources, &system), |_| None);
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert_eq!(files.closed.names(), ["a", "b"]);
}

#[test]
fn cancelled_midway_the_rest_stays_and_nothing_more_is_asked() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b"]);
    let cancel = Arc::new(Mutex::new(None::<Arc<AtomicBool>>));
    let flag = cancel.clone();
    let side = Side::new(&files.closed).with(move |_| {
        flag.lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .store(true, Ordering::Relaxed);
        None
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let sources = vec![files.there("a"), files.there("b")];
    let operation = deletes(FileOpType::Delete, sources.clone(), &system);
    *cancel.lock().unwrap() = Some(operation.cancel_flag.clone());
    let run = run(operation, |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert_eq!((run.asked.len(), system.asked()), (1, 1));
    assert_eq!(files.closed.names(), ["b"]);
    let states: Vec<_> = run.operation.item_states().into_iter().collect();
    assert_eq!(states[0], ItemOutcome::Completed);
    assert_ne!(states[1], ItemOutcome::Completed);
}

#[test]
fn what_came_since_the_question_stays_and_is_told() {
    let files = Files::new(&[]);
    let tree = tree(&files);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let folder = tree.clone();
    let run = run(
        deletes(FileOpType::Delete, vec![tree.clone()], &system),
        move |_| {
            fs::write(folder.join("below/new"), "new").unwrap();
            // The first one keeps its identity number for the test.
            fs::rename(folder.join("a"), folder.join("below/deep/a")).unwrap();
            fs::write(folder.join("a"), "another").unwrap();
            Some(AGREES)
        },
    );
    let left = left(&run);
    assert!(left
        .names
        .iter()
        .any(|name| Path::new(name) == Path::new("tree/a")));
    // A folder that stays for what it holds is told once, by the deepest one.
    assert_eq!((left.failed, left.total), (2, None), "{:?}", left.names);
    assert_eq!(fs::read(tree.join("a")).unwrap(), b"another");
    assert_eq!(fs::read(tree.join("below/new")).unwrap(), b"new");
    assert_eq!(fs::read(tree.join("below/deep/a")).unwrap(), b"a");
    assert!(!tree.join("b").exists() && !tree.join("below/c").exists());
    assert_eq!(run.operation.item_states(), [ItemOutcome::Failed]);
}

#[test]
fn an_administrator_gone_midway_is_asked_for_what_remains() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b", "c"]);
    let first = Side::new(&files.closed);
    *first.last.lock().unwrap() = Some("a");
    let second = Side::new(&files.closed);
    let system = System::new(&files.closed, [Ok(Arc::new(first)), Ok(Arc::new(second))]);
    let sources = ["a", "b", "c"].map(|name| files.there(name)).into();
    let run = run(deletes(FileOpType::Delete, sources, &system), |_| {
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    let counts: Vec<_> = run.asked.iter().map(|item| item.count).collect();
    // Whether the one under way went is not known.
    assert_eq!(counts, [3, 3]);
    assert!(run.asked[1].cause.contains("stopped"));
    assert!(files.closed.names().is_empty());
}

#[test]
fn an_item_refused_as_administrator_does_not_keep_the_others() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b", "c"]);
    let side = Side::new(&files.closed).with(|path| path.ends_with("b").then(refused));
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let sources = ["a", "b", "c"].map(|name| files.there(name)).into();
    let run = run(deletes(FileOpType::Delete, sources, &system), |_| {
        Some(AGREES)
    });
    let left = left(&run);
    assert_eq!((left.names, left.total), (vec!["b".to_string()], Some(3)));
    assert!(matches!(
        AdministratorError::from_message(&left.first),
        Some(AdministratorError::Refused(_))
    ));
    assert_eq!(
        (run.asked.len(), files.closed.names()),
        (1, vec!["b".into()])
    );
}

#[test]
fn a_file_chooser_only_reports_them() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a", "b"]);
    let system = System::new(&files.closed, []);
    let sources = vec![files.there("a"), files.there("b")];
    let operation = deletes(FileOpType::Delete, sources, &system).with_the_users_rights();
    let run = run(operation, |_| Some(AGREES));
    assert_eq!((left(&run).failed, run.asked.len()), (2, 0));
    assert_eq!(files.closed.names(), ["a", "b"]);
}

/// Where the bin is not reached: on Linux, and for an administrator with another account.
#[test]
fn without_the_users_bin_the_question_is_about_a_deletion_for_good() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::inside(&["a"]);
    let tree = tree(&files);
    let mut system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    Arc::get_mut(&mut system).unwrap().recycles = false;
    let sources = vec![files.there("a"), tree.clone()];
    let run = run(deletes(FileOpType::Trash, sources, &system), |item| {
        assert_eq!((item.step, item.count), (FailedStep::Deletion, 2));
        assert!(item.skips_trash);
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!((run.asked.len(), run.operation.processed_files), (1, 2));
    // Not said to be in the bin.
    assert!(run.operation.deleted_for_good);
    assert!(files.closed.names().is_empty());
    assert!(run.history.get_state().undo_stack.is_empty());
    assert_eq!(fs::read(files.mine("target/kept")).unwrap(), b"kept");
}

#[cfg(windows)]
mod bin {
    use super::*;
    use crate::models::error::{ShellDeleteCause, ShellDeleteFailure};
    use crate::models::transaction::TransactionType;

    #[test]
    fn an_administrator_recycles_whole_what_undo_restores() {
        let files = Files::inside(&["a"]);
        let tree = tree(&files);
        let side = Arc::new(Side::new(&files.closed));
        let system = System::new(&files.closed, [Ok(side.clone())]);
        // Inside a folder that goes, an item goes with it.
        let sources = vec![files.there("a"), tree.clone(), tree.join("below")];
        let before = content(&tree);
        let run = run(deletes(FileOpType::Trash, sources, &system), |item| {
            assert_eq!((item.step, item.count), (FailedStep::Recycling, 2));
            Some(AGREES)
        });
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert_eq!((side.changes(), run.operation.processed_files), (2, 2));
        let outcomes = run.operation.item_states();
        assert!(outcomes.iter().all(|it| *it == ItemOutcome::Completed));
        assert!(!run.operation.deleted_for_good);
        assert_eq!(content(&files.closed.bin().join("tree")), before);
        let entry = last(&run);
        assert_eq!(
            (entry.op_type, entry.reach),
            (TransactionType::Delete, HistoryReach::UndoOnly)
        );
        let deleted = entry.details.deleted_items.unwrap();
        assert!(deleted.iter().all(|item| item.identity.is_some()));
        assert_eq!(entry.details.paths.len(), 2);
    }

    #[test]
    fn a_folder_of_the_user_is_asked_about_whole_for_what_it_holds() {
        let files = Files::inside(&["a"]);
        let root = files.closed.root.path().to_path_buf();
        fs::write(root.join("own"), "own").unwrap();
        files.closed.bin();
        let before = content(&root);
        let folder = root.clone();
        let side = Side::new(&files.closed).with(move |path| {
            assert_eq!(path.file_name(), folder.file_name());
            Some(refused())
        });
        let system = System::new(&files.closed, [Ok(Arc::new(side))]);
        let operation = deletes(FileOpType::Trash, vec![root.clone()], &system);
        let run = run(operation, |item| {
            assert_eq!((item.step, item.count), (FailedStep::Recycling, 1));
            Some(AGREES)
        });
        assert_eq!((run.asked.len(), system.asked()), (1, 1));
        assert!(matches!(&run.operation.status, OpStatus::Error(text)
            if matches!(AdministratorError::from_message(text), Some(AdministratorError::Refused(_)))));
        assert_eq!(run.operation.processed_files, 1);
        assert_eq!(content(&root), before);
    }

    #[test]
    fn an_item_that_is_not_found_in_the_bin_has_no_undo() {
        let files = Files::inside(&["a"]);
        let side = Side::new(&files.closed);
        *side.spoiled.lock().unwrap() = true;
        let system = System::new(&files.closed, [Ok(Arc::new(side))]);
        let sources = vec![files.there("a")];
        let run = run(deletes(FileOpType::Trash, sources, &system), |_| {
            Some(AGREES)
        });
        assert!(matches!(&run.operation.status, OpStatus::Error(text)
            if ShellDeleteFailure::from_message(text) == Some(true)
                && ShellDeleteFailure::cause(text) == Some(ShellDeleteCause::NotInBin)));
        assert!(run.history.get_state().undo_stack.is_empty());
    }

    #[test]
    fn an_item_recycled_without_an_answer_keeps_its_undo_and_the_next_are_asked_again() {
        let files = Files::inside(&["a"]);
        let tree = tree(&files);
        let first = Side::new(&files.closed);
        *first.last.lock().unwrap() = Some("tree");
        let second = Side::new(&files.closed);
        let system = System::new(&files.closed, [Ok(Arc::new(first)), Ok(Arc::new(second))]);
        let sources = vec![tree, files.there("a")];
        let run = run(deletes(FileOpType::Trash, sources, &system), |_| {
            Some(AGREES)
        });
        let counts: Vec<_> = run.asked.iter().map(|item| item.count).collect();
        assert_eq!((counts, system.asked()), (vec![2, 1], 2));
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert!(!run.operation.deleted_for_good);
        assert_eq!(last(&run).details.paths.len(), 2);
    }

    #[test]
    fn one_refused_does_not_keep_the_others_and_one_lost_is_asked_again() {
        let files = Files::inside(&["a", "b", "c"]);
        let mut calls = 0;
        let first = Side::new(&files.closed).with(move |path| {
            calls += 1;
            match calls {
                1 => Some(refused()),
                2 => None,
                _ => {
                    assert!(path.ends_with("c"));
                    Some(lost())
                }
            }
        });
        let second = Side::new(&files.closed);
        let system = System::new(&files.closed, [Ok(Arc::new(first)), Ok(Arc::new(second))]);
        let sources = ["a", "b", "c"].map(|name| files.there(name)).into();
        let run = run(deletes(FileOpType::Trash, sources, &system), |_| {
            Some(AGREES)
        });
        let counts: Vec<_> = run.asked.iter().map(|item| item.count).collect();
        assert_eq!(counts, [3, 1]);
        let left = left(&run);
        assert_eq!((left.names, left.total), (vec!["a".to_string()], Some(3)));
        assert_eq!(files.closed.names(), ["a"]);
        assert_eq!(last(&run).details.paths.len(), 2);
    }

    #[test]
    fn kept_by_the_user_nothing_is_recycled_nor_reported() {
        let files = Files::inside(&["a", "b"]);
        let system = System::new(&files.closed, []);
        let sources = vec![files.there("a"), files.there("b")];
        let run = run(deletes(FileOpType::Trash, sources, &system), |_| {
            Some(FailureAnswer::Skip)
        });
        assert_eq!(run.operation.status, OpStatus::Cancelled);
        assert_eq!(files.closed.names(), ["a", "b"]);
        assert!(run.history.get_state().undo_stack.is_empty());
    }
}

/// Each item is opened to know who may delete it: seconds for thousands of them.
#[cfg(windows)]
#[test]
fn a_deletion_cancelled_as_it_begins_looks_at_no_more_items() {
    let files = Files::inside(&["a", "b", "c"]);
    let mut system = System::new(&files.closed, []);
    let sources = ["a", "b", "c"].map(|name| files.there(name)).into();
    let cancel = Arc::new(AtomicBool::new(false));
    let looked = Arc::new(AtomicUsize::new(0));
    let (cancelled, count) = (cancel.clone(), looked.clone());
    Arc::get_mut(&mut system).unwrap().meanwhile = Some(Box::new(move |_| {
        cancelled.store(true, Ordering::Relaxed);
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let mut operation = deletes(FileOpType::Trash, sources, &system);
    operation.cancel_flag = cancel;
    let run = run(operation, |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert_eq!(looked.load(Ordering::Relaxed), 1);
    assert_eq!(files.closed.names(), ["a", "b", "c"]);
}
