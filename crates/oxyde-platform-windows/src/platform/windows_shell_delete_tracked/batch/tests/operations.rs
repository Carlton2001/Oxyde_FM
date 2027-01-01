use super::*;
use std::fs;
use std::sync::{atomic::AtomicBool, Arc};

fn control() -> ShellDeleteControl {
    ShellDeleteControl {
        cancel: Arc::new(AtomicBool::new(false)),
        pause: Arc::new(AtomicBool::new(false)),
        turbo: Arc::new(AtomicBool::new(true)),
        allowed: None,
    }
}

fn files(root: &Path) -> Vec<(PathBuf, bool, HistoryFileIdentity)> {
    files_with_count(root, 3)
}

fn files_with_count(root: &Path, count: usize) -> Vec<(PathBuf, bool, HistoryFileIdentity)> {
    (0..count)
        .map(|index| {
            let path = root.join(format!("fixture-{index}.txt"));
            fs::write(&path, b"test fixture").unwrap();
            let file = fs::File::open(&path).unwrap();
            let proof = HistoryFileIdentity::from_file(&file).unwrap();
            (path, false, proof) // Permanent deletion of private fixtures only, never the user's trash.
        })
        .collect()
}

#[test]
fn native_file_batch_returns_one_confirmed_receipt_per_fixture() {
    for count in [3, 256] {
        let root = tempfile::tempdir().unwrap();
        let files = files_with_count(root.path(), count);
        let outcomes = run_files(files.clone(), control());
        assert_eq!(outcomes.len(), files.len());
        for ((path, _, _), outcome) in files.iter().zip(outcomes) {
            assert!(outcome.completed, "{path:?}: {:?}", outcome.error);
            assert!(outcome.error.is_none(), "{:?}", outcome.error);
            assert!(!path.exists());
        }
    }
}

#[test]
fn cancellation_before_a_paused_batch_preserves_every_fixture() {
    let root = tempfile::tempdir().unwrap();
    let files = files(root.path());
    let control = control();
    control.pause.store(true, Ordering::Relaxed);
    control.cancel.store(true, Ordering::Relaxed);
    let outcomes = run_files(files.clone(), control);
    assert_eq!(outcomes.len(), files.len());
    assert!(outcomes
        .iter()
        .all(|outcome| !outcome.completed && outcome.error.is_some()));
    assert!(files.iter().all(|(path, _, _)| path.exists()));
}

#[test]
fn wrong_identity_prevents_deleting_the_replaced_item_and_reports_other_receipts() {
    let root = tempfile::tempdir().unwrap();
    let mut files = files(root.path());
    files[0].2 = files[1].2;
    let outcomes = run_files(files.clone(), control());
    assert_eq!(outcomes.len(), files.len());
    assert!(files[0].0.exists());
    assert!(!outcomes[0].completed);
    assert!(outcomes[0].error.is_some());
    // The refusal aborts the native operation; the siblings run in the next one.
    for (path, _, _) in &files[1..] {
        assert!(!path.exists(), "{path:?}");
    }
    for ((path, _, _), outcome) in files.iter().zip(outcomes) {
        assert_eq!(outcome.completed, !path.exists());
    }
}

#[test]
fn a_file_that_vanished_before_the_batch_does_not_stop_the_others() {
    let root = tempfile::tempdir().unwrap();
    let files = files_with_count(root.path(), 4);
    fs::remove_file(&files[2].0).unwrap();
    let outcomes = run_files(files.clone(), control());
    assert_eq!(outcomes.len(), files.len());
    assert!(!outcomes[2].completed && outcomes[2].error.is_some());
    for index in [0, 1, 3] {
        assert!(
            outcomes[index].completed,
            "{index}: {:?}",
            outcomes[index].error
        );
        assert!(
            outcomes[index].error.is_none(),
            "{index}: {:?}",
            outcomes[index].error
        );
        assert!(!files[index].0.exists());
    }
}

#[test]
fn callback_cancellation_keeps_an_earlier_success_receipt() {
    std::thread::spawn(|| {
        let _apartment = Apartment::new().unwrap();
        let root = tempfile::tempdir().unwrap();
        let files = files(root.path());
        let buffer =
            crate::platform::windows_shell_delete::source_buffer(&[files[0].0.clone()]).unwrap();
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(PCWSTR(buffer.as_ptr()), None).unwrap() };
        let receipt = Rc::new(RefCell::new(Receipt::default()));
        let control = control();
        let sink: IFileOperationProgressSink = DeleteSink {
            root: item.clone(),
            path: files[0].0.clone(),
            proof: Some(files[0].2),
            receipt: receipt.clone(),
            folder: Default::default(),
            control: Some(control.clone()),
        }
        .into();
        unsafe {
            sink.PreDeleteItem(0, &item).unwrap();
            fs::rename(&files[0].0, root.path().join("saved")).unwrap();
            sink.PostDeleteItem(0, &item, S_OK, None).unwrap();
            control.cancel.store(true, Ordering::Relaxed);
            assert!(sink.UpdateProgress(3, 1).is_err());
        }
        let outcome = receipt
            .borrow_mut()
            .outcome(Err(Error::from_hresult(E_ABORT)), true);
        assert!(outcome.completed);
        assert!(outcome.error.is_some());
    })
    .join()
    .unwrap();
}

#[test]
fn a_locked_file_does_not_stop_the_rest_of_the_batch() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let files = files_with_count(root.path(), 5);
    // No sharing: Windows refuses to delete this fixture while it stays open.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&files[1].0)
        .unwrap();
    let outcomes = run_files(files.clone(), control());
    drop(lock);
    assert_eq!(outcomes.len(), files.len());
    assert!(!outcomes[1].completed && outcomes[1].error.is_some());
    assert!(files[1].0.exists());
    for index in [0, 2, 3, 4] {
        assert!(
            outcomes[index].completed,
            "{index}: {:?}",
            outcomes[index].error
        );
        assert!(
            outcomes[index].error.is_none(),
            "{index}: {:?}",
            outcomes[index].error
        );
        assert!(!files[index].0.exists());
    }
}
