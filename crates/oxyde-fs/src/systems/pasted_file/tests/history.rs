use super::*;
use crate::commands::ops::{redo_last_action, undo_last_action};
use crate::models::{CommandError, HistoryManager};
#[cfg(unix)]
use crate::platform::{Administrator, BatchControl, BatchOutcome, ProtectedCopy, ProtectedRemoval};
use std::fs;

const BYTES: &[u8] = b"pasted contents";

/// A file written in a folder of its own, and the history that records it.
fn pasted() -> (
    tempfile::TempDir,
    PathBuf,
    HistoryManager,
    tokio::runtime::Runtime,
) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Pasted image.png");
    let history = HistoryManager::new();
    history.push(transaction(write(&path, BYTES).unwrap()));
    (root, path, history, tokio::runtime::Runtime::new().unwrap())
}

fn issue(error: CommandError) -> Issue {
    match error {
        CommandError::LinkHistory(failure) => failure.issue,
        other => panic!("{other}"),
    }
}

#[test]
fn writing_replaces_nothing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("taken.png");
    fs::write(&path, b"the user's").unwrap();

    let error = write(&path, BYTES).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&path).unwrap(), b"the user's");
}

#[test]
fn undo_removes_the_file_and_redo_writes_it_again() {
    let (_root, path, history, runtime) = pasted();

    for _ in 0..2 {
        runtime.block_on(undo_last_action(&history)).unwrap();
        assert!(!path.exists());
        runtime.block_on(redo_last_action(&history)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), BYTES);
    }
}

#[test]
fn undo_keeps_a_file_changed_since() {
    let (_root, path, history, runtime) = pasted();
    // The same length: only the contents tell.
    fs::write(&path, b"edited contents").unwrap();

    let error = runtime.block_on(undo_last_action(&history)).unwrap_err();

    assert_eq!(issue(error), Issue::Changed);
    assert_eq!(fs::read(&path).unwrap(), b"edited contents");
}

#[test]
fn undo_of_a_file_deleted_since_gives_way_to_the_action_before() {
    let (root, path, history, runtime) = pasted();
    let newer = root.path().join("newer.png");
    history.push(transaction(write(&newer, BYTES).unwrap()));
    fs::remove_file(&newer).unwrap();

    runtime.block_on(undo_last_action(&history)).unwrap();
    assert!(path.exists());
    // Its bytes are gone: no Redo that would fail for ever.
    assert!(history.get_state().redo_stack.is_empty());
    runtime.block_on(undo_last_action(&history)).unwrap();

    assert!(!path.exists());
    runtime.block_on(redo_last_action(&history)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), BYTES);
}

#[test]
fn redo_does_not_replace_what_took_the_name() {
    let (_root, path, history, runtime) = pasted();
    runtime.block_on(undo_last_action(&history)).unwrap();
    fs::write(&path, b"newer").unwrap();

    let error = runtime.block_on(redo_last_action(&history)).unwrap_err();

    assert_eq!(issue(error), Issue::Conflict);
    assert_eq!(fs::read(&path).unwrap(), b"newer");
}

#[test]
fn the_bytes_are_held_only_while_the_paste_is_undone() {
    let root = tempfile::tempdir().unwrap();
    let written = write(&root.path().join("a.png"), BYTES).unwrap();
    assert!(written.bytes.is_none());
    let mut details = transaction(written).details;
    let held = |details: &TransactionDetails| {
        details
            .pasted_file
            .as_ref()
            .is_some_and(|pasted| pasted.bytes.is_some())
    };

    undo(&mut details, None).unwrap();
    assert!(held(&details));
    redo(&mut details, None).unwrap();
    assert!(!held(&details));
}

/// Copies the file asked for, and keeps the mode of the folder it was handed from.
#[cfg(unix)]
#[derive(Default)]
struct Elevated(std::sync::Mutex<Option<(PathBuf, u32)>>);

#[cfg(unix)]
impl Administrator for Elevated {
    fn create_folder(&self, _: &Path) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError> {
        use std::os::unix::fs::PermissionsExt;
        let contents = contents.expect("the contents");
        let folder = contents.parent().expect("a folder");
        let mode = fs::metadata(folder)?.permissions().mode();
        *self.0.lock().unwrap() = Some((folder.to_path_buf(), mode));
        fs::copy(contents, path)?;
        Ok(path.to_path_buf())
    }
    fn rename(&self, _: &Path, _: &Path, _: bool) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn remove_empty_folder(&self, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
    fn copy_files(&self, _: Vec<ProtectedCopy>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn remove_files(&self, _: Vec<ProtectedRemoval>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn replace_file(&self, _: &Path, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
}

#[cfg(unix)]
#[test]
fn an_administrator_writes_it_again_from_a_folder_of_the_users_own() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a.png");
    let mut details = transaction(write(&path, BYTES).unwrap()).details;
    undo(&mut details, None).unwrap();
    let elevated = Elevated::default();

    redo(&mut details, Some((&elevated, &|_| true))).unwrap();

    assert_eq!(fs::read(&path).unwrap(), BYTES);
    let (folder, mode) = elevated.0.lock().unwrap().take().unwrap();
    // Nobody else reads what was pasted, and nothing of it is left.
    assert_eq!(mode & 0o077, 0);
    assert!(!folder.exists());
}
