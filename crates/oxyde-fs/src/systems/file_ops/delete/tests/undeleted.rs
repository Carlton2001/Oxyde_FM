//! Real deletions that some items refuse.
use super::*;
use crate::systems::file_ops::{FileOpType, FileOperation, FileOperationManager, ItemOutcome};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

/// Keeps `path` from being deleted until it is dropped.
struct Kept {
    #[cfg(unix)]
    folder: PathBuf,
    #[cfg(windows)]
    _open: fs::File,
}

impl Kept {
    #[cfg(windows)]
    fn file(path: &Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::File::options().read(true).share_mode(1).open(path);
        Self {
            _open: open.unwrap(),
        }
    }

    /// The folder of the file denies its removal.
    #[cfg(unix)]
    fn file(path: &Path) -> Self {
        let folder = path.parent().unwrap().to_path_buf();
        set_mode(&folder, 0o555);
        Self { folder }
    }
}

#[cfg(unix)]
impl Drop for Kept {
    fn drop(&mut self) {
        set_mode(&self.folder, 0o755);
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Root removes everything.
fn removes_all() -> bool {
    #[cfg(unix)]
    return rustix::process::geteuid().is_root();
    #[cfg(not(unix))]
    false
}

fn folder(root: &Path, name: &str) -> PathBuf {
    let folder = root.join(name);
    for inner in ["a", "b", "c"] {
        fs::create_dir_all(folder.join(inner)).unwrap();
        fs::write(folder.join(inner).join("file"), inner).unwrap();
    }
    folder
}

fn delete(selected: Vec<PathBuf>, turbo: bool) -> (Result<(), String>, Vec<bool>) {
    let operation = FileOperation::new(FileOpType::Delete, selected.clone(), None, None);
    operation
        .turbo_flag
        .store(turbo, std::sync::atomic::Ordering::Relaxed);
    let operation = Arc::new(Mutex::new(operation));
    let result = FileOperationManager::perform_delete(&operation, selected.clone());
    let operation = operation.lock().unwrap();
    let outcomes = operation.snapshot_item_outcomes();
    let failed = |path: &PathBuf| outcomes[path] != ItemOutcome::Completed;
    (result, selected.iter().map(failed).collect())
}

#[test]
fn a_selected_folder_loses_all_but_what_is_refused() {
    if removes_all() {
        return;
    }
    for turbo in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let selected = folder(root.path(), "selected");
        let kept = Kept::file(&selected.join("b").join("file"));
        let (result, failed) = delete(vec![selected.clone()], turbo);
        let report = DeleteBatchFailure::from_message(&result.unwrap_err()).unwrap();
        let name = Path::new("selected").join("b").join("file");
        assert_eq!(report.names, [name.to_string_lossy()]);
        assert_eq!((report.failed, report.total), (1, None));
        assert!(!report.unfinished);
        assert_eq!(failed, [true]);
        assert_eq!(fs::read(selected.join("b").join("file")).unwrap(), b"b");
        assert!(!selected.join("a").exists() && !selected.join("c").exists());
        // Nothing keeps it any longer.
        drop(kept);
        let (result, failed) = delete(vec![selected.clone()], turbo);
        assert_eq!((result, failed), (Ok(()), vec![false]));
        assert!(!selected.exists());
    }
}

#[test]
fn the_items_refused_among_several_are_named_in_the_order_of_the_selection() {
    if removes_all() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let selected = folder(root.path(), "selected");
    let files: Vec<_> = ["a", "b", "c"]
        .map(|name| selected.join(name).join("file"))
        .into();
    let kept = [Kept::file(&files[0]), Kept::file(&files[2])];
    let (result, failed) = delete(files.clone(), true);
    drop(kept);
    let report = DeleteBatchFailure::from_message(&result.unwrap_err()).unwrap();
    assert_eq!((report.failed, report.total), (2, Some(3)));
    assert_eq!(report.names, ["file", "file"]);
    assert_eq!(failed, [true, false, true]);
    assert!(files[0].exists() && !files[1].exists() && files[2].exists());
}

#[test]
fn an_item_selected_alone_keeps_its_own_error() {
    if removes_all() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let file = folder(root.path(), "selected").join("a").join("file");
    let kept = Kept::file(&file);
    let (result, failed) = delete(vec![file], false);
    drop(kept);
    let error = result.unwrap_err();
    assert_eq!(DeleteBatchFailure::from_message(&error), None, "{error}");
    assert_eq!(failed, [true]);
}

#[test]
fn only_the_first_names_are_kept_and_a_volume_gone_ends_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let selected = root.path().join("selected");
    let undeleted = Undeleted::default();
    let denied = || io::Error::from(ErrorKind::PermissionDenied);
    for index in 0..DeleteBatchFailure::NAMED + 5 {
        let path = selected.join(index.to_string());
        let kept = undeleted.keep(0, &selected, &path, denied(), true);
        kept.unwrap();
    }
    let gone = io::Error::from(ErrorKind::NotConnected);
    let path = selected.join("last");
    let error = undeleted.keep(0, &selected, &path, gone, true).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotConnected);
    let report = undeleted.outcome(1).unwrap_err();
    let report = DeleteBatchFailure::from_message(&report).unwrap();
    assert_eq!(report.failed, DeleteBatchFailure::NAMED + 5);
    assert!(report.unfinished);
    assert_eq!(report.names.len(), DeleteBatchFailure::NAMED);
}
