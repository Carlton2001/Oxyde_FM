use super::super::super::file_operations::{RetriedWork, Retry};
use super::super::super::headless_tests::{with_app, with_app_until};
use super::super::super::trash_settings::{DeleteTarget, PendingDelete};
use super::*;
use oxyde_fs::systems::file_ops::FileOpType;

#[test]
fn a_file_leaves_with_an_operation_on_itself_or_its_folder() {
    let leaving = HashSet::from([
        PathBuf::from("root/deleted"),
        PathBuf::from("root/file.txt"),
    ]);
    assert!(is_leaving("root/file.txt", &leaving));
    assert!(is_leaving("root/deleted/deep/file.txt", &leaving));
    assert!(!is_leaving("root/deleted2/file.txt", &leaving));
    assert!(!is_leaving("root", &leaving));
    assert!(!is_leaving("root/file.txt", &HashSet::new()));
}

/// A name that is no Unicode, which results give encoded and operations as it is.
#[test]
fn a_file_leaves_under_its_encoded_name() {
    #[cfg(target_os = "windows")]
    let name: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800]);
    #[cfg(not(target_os = "windows"))]
    let name: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF]);
    let path = Path::new("root").join(name);
    let encoded = path_text::encode(&path);
    assert!(path_text::is_encoded(&encoded));
    assert!(is_leaving(&encoded, &HashSet::from([path])));
    assert!(!is_leaving(
        &encoded,
        &HashSet::from([PathBuf::from("root/a")])
    ));
}

fn check(found: &[&Path], leaving: &[&Path]) -> LastCopyCheck {
    let entries = found
        .iter()
        .map(|path| {
            let mut entry = oxyde_platform_api::models::file_entry_from_metadata(
                path,
                &std::fs::symlink_metadata(path).unwrap(),
            );
            entry.duplicate = Some(Default::default());
            FoundFile::of(&entry).unwrap()
        })
        .collect();
    LastCopyCheck {
        found: Arc::new(entries),
        by_size: true,
        leaving: leaving.iter().map(|path| path.to_path_buf()).collect(),
        postponed: false,
    }
}

/// The names a deletion of `paths` would take the last copy of.
fn refused(mut check: LastCopyCheck, paths: &[&Path]) -> usize {
    let doomed = paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    check.last_copies(&doomed).len()
}

#[test]
fn a_copy_being_deleted_is_none_to_count_on() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a", "b", "c"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"same").unwrap();
        path
    });
    assert_eq!(refused(check(&[&a, &b, &c], &[]), &[&a]), 0);
    assert_eq!(refused(check(&[&a, &b, &c], &[&b]), &[&a]), 0);
    assert_eq!(refused(check(&[&a, &b, &c], &[&b, &c]), &[&a]), 1);
    assert_eq!(refused(check(&[&a, &b, &c], &[]), &[&a, &b, &c]), 1);
    // Asked again, a deletion under way counts as one.
    assert_eq!(refused(check(&[&a, &b], &[&a]), &[&a]), 0);
}

/// The results of a search by size that found `paths`, of a tab closed since.
fn copies(paths: &[&Path]) -> CopiesToKeep {
    let check = check(paths, &[]);
    CopiesToKeep {
        tab: "closed".into(),
        path: String::new(),
        found: check.found,
        by_size: true,
        by_name: false,
        renames: Default::default(),
        checked: None,
    }
}

fn two_copies() -> (tempfile::TempDir, [PathBuf; 2], CopiesToKeep) {
    let folder = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|name| folder.path().join(name));
    for path in &paths {
        std::fs::write(path, b"same").unwrap();
    }
    let copies = copies(&[&paths[0], &paths[1]]);
    (folder, paths, copies)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Once the deletion under check is queued or refused.
async fn settled(app: gpui::Entity<OxydeApp>, cx: &mut AsyncApp) {
    for _ in 0..500 {
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(10));
        timer.await;
        if app.update(cx, |app, _| !app.trash_delete_check_pending) {
            return;
        }
    }
    panic!("the check does not end");
}

#[::core::prelude::v1::test]
fn a_copy_gone_while_the_question_is_asked_refuses_the_deletion() {
    with_app_until(|app, cx| {
        let (folder, [a, b], copies) = two_copies();
        app.handle = Some(cx.entity());
        app.pending_trash_delete = Some(PendingDelete {
            target: DeleteTarget::Files {
                permanent: true,
                administered: false,
            },
            paths: vec![text(&a)],
            copies: Some(copies),
            names: Vec::new(),
            count: 1,
            permanent_prompt: true,
            focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
        });
        std::fs::remove_file(b).unwrap();
        app.answer_delete(true, cx);
        let app = cx.entity();
        let mut cx = cx.to_async();
        async move {
            settled(app.clone(), &mut cx).await;
            app.update(&mut cx, |app, _| {
                assert!(app.file_ops.list_operations().is_empty());
                let notice = app.file_operation_notice.as_ref().unwrap();
                assert_eq!(*notice, (Message::DuplicateLastCopy, text(&a)));
            });
            assert!(a.exists());
            drop(folder);
        }
    });
}

#[::core::prelude::v1::test]
fn a_retry_leaves_the_last_copy() {
    with_app_until(|app, cx| {
        let (folder, [a, b], copies) = two_copies();
        app.handle = Some(cx.entity());
        app.file_operation_notice = Some((Message::TransferFailed, String::new()));
        app.notice_retry = Some(Retry {
            detail: String::new(),
            work: RetriedWork::Deletion {
                paths: vec![text(&a)],
                permanent: true,
            },
            staging: None,
            copies: Some(copies),
        });
        std::fs::remove_file(b).unwrap();
        app.retry_from_notice(cx);
        let app = cx.entity();
        let mut cx = cx.to_async();
        async move {
            settled(app.clone(), &mut cx).await;
            app.update(&mut cx, |app, _| {
                assert!(app.file_ops.list_operations().is_empty());
                assert!(app.file_operation_notice.is_some());
            });
            assert!(a.exists());
            drop(folder);
        }
    });
}

#[::core::prelude::v1::test]
fn two_deletions_checked_at_once_do_not_count_on_each_other() {
    with_app(|app, cx| {
        let (_folder, [a, b], copies) = two_copies();
        let (a, b) = (text(&a), text(&b));
        app.queue_deletion(vec![a.clone()], true, Some(copies.clone()), cx);
        let mut check = app.last_copy_check(&copies, std::slice::from_ref(&b));
        assert_eq!(check.last_copies(&[b.clone()].into()), [b.as_str()]);
        // The same one asked twice is refused by neither.
        let mut check = app.last_copy_check(&copies, std::slice::from_ref(&a));
        assert!(check.last_copies(&[a].into()).is_empty());
        // Given up, a deletion takes nothing.
        app.deletions_checked.clear();
        let mut check = app.last_copy_check(&copies, std::slice::from_ref(&b));
        assert!(check.last_copies(&[b].into()).is_empty());
    });
}

#[::core::prelude::v1::test]
fn a_file_brought_back_is_no_copy_of_files_compared_without_it() {
    with_app(|app, _| {
        let (folder, [a, b], _) = two_copies();
        let c = folder.path().join("c");
        std::fs::write(&c, b"else").unwrap();
        let listed = |paths: &[&Path], content: DuplicateContent| {
            let listed = paths.iter().map(|path| {
                let metadata = std::fs::symlink_metadata(path).unwrap();
                let mut entry =
                    oxyde_platform_api::models::file_entry_from_metadata(path, &metadata);
                entry.duplicate = Some(oxyde_platform_api::models::DuplicateMember {
                    content,
                    ..Default::default()
                });
                entry
            });
            let options = oxyde_search::commands::duplicates::DuplicateSearchOptions {
                by_size: true,
                ..Default::default()
            };
            super::super::result_tests::tab(listed.collect(), options)
        };
        let shown = app.state.active_tab_mut().unwrap();
        *shown = listed(&[&a, &b], DuplicateContent::Identical);
        let copies = CopiesToKeep::of(shown).unwrap();
        // While the question is asked, the third file comes back and the copy goes.
        shown.duplicates = listed(&[&a, &b, &c], DuplicateContent::NotCompared).duplicates;
        std::fs::remove_file(b).unwrap();
        let a = text(&a);
        let mut check = app.last_copy_check(&copies, std::slice::from_ref(&a));
        assert_eq!(check.last_copies(&[a.clone()].into()), [a]);
    });
}

#[::core::prelude::v1::test]
fn a_deletion_that_waited_leaves_the_last_copy_as_it_starts() {
    with_app_until(|app, cx| {
        let (folder, [a, b], copies) = two_copies();
        app.handle = Some(cx.entity());
        // Checked while the other copy was there, which goes before the deletion starts.
        app.queue_trash_delete(vec![text(&a)], true, Some(copies), cx);
        std::fs::remove_file(b).unwrap();
        let app = cx.entity();
        let mut cx = cx.to_async();
        async move {
            for _ in 0..500 {
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(10));
                timer.await;
                if app.update(&mut cx, |app, _| app.file_operation_notice.is_some()) {
                    break;
                }
            }
            app.update(&mut cx, |app, _| {
                let notice = app.file_operation_notice.as_ref().unwrap();
                assert_eq!(*notice, (Message::DuplicateLastCopy, text(&a)));
                // Asking again would be refused again.
                assert!(app.notice_retry.is_none());
                let [op] = &app.file_ops.list_operations()[..] else {
                    panic!("one deletion");
                };
                assert!(matches!(&op.status, OpStatus::Error(error)
                    if LastCopyRefusal::from_message(error).is_some()));
            });
            assert!(a.exists());
            drop(folder);
        }
    });
}

/// Seen through a link, a folder gives its files a second path.
#[::core::prelude::v1::test]
fn a_copy_leaving_by_another_path_is_none_to_count_on() {
    let folder = tempfile::tempdir().unwrap();
    // As a search names its results.
    let root = resolved_folder(folder.path()).unwrap();
    let real = root.join("real");
    std::fs::create_dir_all(real.join("album")).unwrap();
    let [a, b] = [root.join("a"), real.join("album").join("b")];
    for path in [&a, &b] {
        std::fs::write(path, b"same").unwrap();
    }
    let link = root.join("link");
    #[cfg(target_os = "windows")]
    let linked = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&link, &real])
        .output()
        .unwrap()
        .status
        .success();
    #[cfg(not(target_os = "windows"))]
    let linked = std::os::unix::fs::symlink(&real, &link).is_ok();
    assert!(linked);
    let leaving = [link.join("album").join("b"), link.join("album")];
    for path in &leaving {
        assert_eq!(refused(check(&[&a, &b], &[path]), &[&a]), 1, "{path:?}");
    }
    // Deleting the link itself takes nothing of the folder it leads to.
    assert_eq!(refused(check(&[&a, &b], &[&link]), &[&a]), 0);
}

#[::core::prelude::v1::test]
fn a_deletion_about_to_start_does_not_count_on_what_others_take() {
    let (_folder, [a, b], copies) = two_copies();
    let deletion =
        |path: &Path| FileOperation::new(FileOpType::Delete, vec![path.to_path_buf()], None, None);
    let operations = Arc::new(FileOperationManager::new());
    let history = Arc::new(HistoryManager::new());
    let op = deletion(&a);
    // Another program did not take the copy, nor does another operation.
    let check = copies.check_again(&[text(&a)], &op, &operations, &history);
    assert_eq!(check.ask(), Ok(()));
    // Paused, another deletion is under way and its file still there.
    let other = deletion(&b);
    other.pause_flag.store(true, Ordering::Relaxed);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let other = operations.queue_operation_on(runtime.handle(), history.clone(), other);
    let refused = check.ask().unwrap_err();
    assert_eq!(
        LastCopyRefusal::from_message(&refused),
        Some(LastCopyRefusal::LastCopies(vec![text(&a)]))
    );
    operations.cancel_operation(&other);
    assert!(b.exists());
    // Without the operations, nothing tells what stays.
    let gone = Arc::new(FileOperationManager::new());
    let check = copies.check_again(&[text(&a)], &op, &gone, &history);
    drop(gone);
    let refused = check.ask().unwrap_err();
    assert_eq!(
        LastCopyRefusal::from_message(&refused),
        Some(LastCopyRefusal::NoAnswer)
    );
}

#[::core::prelude::v1::test]
fn a_copy_renamed_during_the_wait_still_counts() {
    let (folder, [a, b], copies) = two_copies();
    let operations = Arc::new(FileOperationManager::new());
    let op = FileOperation::new(FileOpType::Delete, vec![a.clone()], None, None);
    let check = copies.check_again(&[text(&a)], &op, &operations, &Default::default());
    let renamed = folder.path().join("renamed");
    std::fs::rename(&b, &renamed).unwrap();
    assert!(check.ask().is_err());
    let mut renames = copies.renames.lock().unwrap();
    renames.push((text(&b), text(&renamed)));
    drop(renames);
    assert_eq!(check.ask(), Ok(()));
}

#[::core::prelude::v1::test]
fn an_undo_is_waited_for_and_asks_again() {
    use oxyde_fs::models::{Transaction, TransactionDetails, TransactionType};
    let (_folder, [a, b], mut copies) = two_copies();
    let operations = Arc::new(FileOperationManager::new());
    let history = Arc::new(HistoryManager::new());
    history.push(Transaction::new(
        TransactionType::Move,
        TransactionDetails::default(),
    ));
    let op = FileOperation::new(FileOpType::Delete, vec![a.clone()], None, None);
    // Checked just before, when nothing else had begun.
    copies.checked = Some((Instant::now(), begun(&operations, &history)));
    let check = copies.check_again(&[text(&a)], &op, &operations, &history);
    // The deletion itself is queued meanwhile.
    operations.queue_operation_on(
        tokio::runtime::Runtime::new().unwrap().handle(),
        history.clone(),
        FileOperation::new(FileOpType::Copy, Vec::new(), None, None),
    );
    std::fs::remove_file(&b).unwrap();
    assert_eq!(check.ask(), Ok(()));
    let undo = history.begin_undo().unwrap().unwrap();
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| check.ask());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!asked.is_finished());
        undo.complete();
        assert!(asked.join().unwrap().is_err());
    });
    // Stopped, the deletion waits no more.
    let _redo = history.begin_redo().unwrap();
    op.cancel_flag.store(true, Ordering::Relaxed);
    let stopped = check.ask().unwrap_err();
    assert_eq!(LastCopyRefusal::from_message(&stopped), None);
}
