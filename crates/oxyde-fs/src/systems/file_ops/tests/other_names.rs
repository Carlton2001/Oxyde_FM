//! Copies and moves of names that are not valid Unicode, beside one that looks the same.
use super::*;
use crate::commands::ops::{check_conflicts, redo_last_action, undo_last_action};
use crate::models::ConflictAction;
use crate::utils::path_text::encode;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

/// `before`, a unit no text holds, then `after`.
fn name(before: &str, after: &str) -> OsString {
    #[cfg(unix)]
    let unit = std::os::unix::ffi::OsStringExt::from_vec(vec![0xe9]);
    #[cfg(windows)]
    let unit = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
    let unit: OsString = unit;
    [before.into(), unit, after.into()].into_iter().collect()
}

struct Fixture {
    root: tempfile::TempDir,
    /// As Linux gives them, on another volume.
    target: tempfile::TempDir,
    history: Arc<HistoryManager>,
    runtime: tokio::runtime::Runtime,
}

impl Fixture {
    fn new(target: tempfile::TempDir) -> Self {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(name("doss", "ier"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(name("a", ".txt")), "invalid").unwrap();
        std::fs::write(folder.join("a\u{FFFD}.txt"), "lookalike").unwrap();
        std::fs::write(root.path().join(name("b", ".txt")), "file").unwrap();
        Self {
            root,
            target,
            history: Arc::new(HistoryManager::new()),
            runtime: tokio::runtime::Runtime::new().unwrap(),
        }
    }

    fn sources(&self) -> Vec<String> {
        let names = [name("doss", "ier"), name("b", ".txt")];
        names
            .map(|name| encode(&self.root.path().join(name)))
            .into()
    }

    /// Done from the text the interface has of each path.
    fn run(&self, kind: FileOpType, target: &Path, decided: Option<ConflictAction>) -> OpStatus {
        let sources = self.sources();
        let decided = decided.map(|action| {
            let found = self.conflicts(target);
            let texts = found.into_iter().map(|conflict| conflict.source.path);
            texts.map(|path| (path, action)).collect()
        });
        let paths = sources.into_iter().map(PathBuf::from).collect();
        let target = PathBuf::from(encode(target));
        let operation = FileOperation::new(kind, paths, Some(target), decided);
        let manager = FileOperationManager::new();
        let handle = self.runtime.handle();
        let id = manager.queue_operation_on(handle, self.history.clone(), operation);
        for _ in 0..3000 {
            let status = manager.get_operation(&id).unwrap().status;
            if FileOperationManager::is_final(&status) {
                return status;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the operation did not end")
    }

    fn conflicts(&self, target: &Path) -> Vec<crate::models::ConflictEntry> {
        let found = check_conflicts(self.sources(), encode(target));
        self.runtime.block_on(found).unwrap()
    }
}

/// Every file below `root` with its content.
fn content(root: &Path) -> BTreeMap<PathBuf, String> {
    let files = walkdir::WalkDir::new(root).into_iter().map(Result::unwrap);
    let files = files.filter(|entry| entry.file_type().is_file());
    let named = |entry: walkdir::DirEntry| {
        let below = entry.path().strip_prefix(root).unwrap().to_path_buf();
        (below, std::fs::read_to_string(entry.path()).unwrap())
    };
    files.map(named).collect()
}

/// Folders whose names lead to the same text, on this volume and on another when there is one.
fn targets() -> Vec<tempfile::TempDir> {
    let elsewhere = cfg!(unix).then(|| tempfile::tempdir_in("/dev/shm").unwrap());
    let here = tempfile::tempdir().unwrap();
    std::iter::once(here).chain(elsewhere).collect()
}

#[::core::prelude::v1::test]
fn such_names_are_copied_and_moved_with_undo_and_redo() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for target in targets() {
            let fixture = Fixture::new(target);
            let before = content(fixture.root.path());
            assert_eq!(before.len(), 3);
            // A folder of such a name receives them.
            let target = fixture.target.path().join(name("reçu", ""));
            std::fs::create_dir(&target).unwrap();
            let source_left = || {
                let left = content(fixture.root.path());
                assert_eq!(left.is_empty(), kind == FileOpType::Move);
            };
            assert_eq!(
                fixture.run(kind.clone(), &target, None),
                OpStatus::Completed
            );
            assert_eq!(content(&target), before);
            source_left();
            let undone = fixture.runtime.block_on(undo_last_action(&fixture.history));
            undone.unwrap();
            assert_eq!(content(fixture.root.path()), before);
            assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
            let redone = fixture.runtime.block_on(redo_last_action(&fixture.history));
            redone.unwrap();
            assert_eq!(content(&target), before);
            source_left();
        }
    }
}

#[::core::prelude::v1::test]
fn their_conflicts_are_asked_about_and_settled() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for action in [
            ConflictAction::Replace,
            ConflictAction::KeepBoth,
            ConflictAction::Skip,
        ] {
            let fixture = Fixture::new(tempfile::tempdir().unwrap());
            let target = fixture.target.path();
            let folder = target.join(name("doss", "ier"));
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join(name("a", ".txt")), "there").unwrap();
            std::fs::write(target.join(name("b", ".txt")), "there").unwrap();
            // The one that only looks the same is no conflict.
            std::fs::write(target.join("b\u{FFFD}.txt"), "other").unwrap();
            assert_eq!(fixture.conflicts(target).len(), 3);
            let status = fixture.run(kind.clone(), target, Some(action));
            assert_eq!(status, OpStatus::Completed);
            let after = content(target);
            assert_eq!(after[Path::new("b\u{FFFD}.txt")], "other");
            let file = &after[Path::new(&name("b", ".txt"))];
            let nested = &after[&Path::new(&name("doss", "ier")).join(name("a", ".txt"))];
            let left = content(fixture.root.path());
            match action {
                ConflictAction::Replace => {
                    assert_eq!((&**file, &**nested), ("file", "invalid"));
                    assert_eq!(left.is_empty(), kind == FileOpType::Move);
                }
                ConflictAction::KeepBoth => {
                    assert_eq!((&**file, &**nested), ("there", "there"));
                    assert_eq!(after[Path::new(&name("b", " (2).txt"))], "file");
                }
                ConflictAction::Skip => {
                    assert_eq!((&**file, &**nested), ("there", "there"));
                    assert_eq!(left[Path::new(&name("b", ".txt"))], "file");
                }
            }
        }
    }
}

/// Their text would be cut or changed on the way.
#[::core::prelude::v1::test]
fn a_device_is_not_sent_such_names() {
    use crate::models::error::UnrepresentablePathFailure;
    use crate::systems::file_ops::portable::fake::{Phone, STORAGE};
    let phone = Phone::plug();
    let fixture = Fixture::new(tempfile::tempdir().unwrap());
    let found = check_conflicts(fixture.sources(), STORAGE.into());
    let refused = fixture.runtime.block_on(found).unwrap_err().to_string();
    assert!(UnrepresentablePathFailure::from_message(&refused).is_some());
    let status = fixture.run(FileOpType::Copy, Path::new(STORAGE), None);
    let OpStatus::Error(refused) = status else {
        panic!("{status:?}")
    };
    assert!(UnrepresentablePathFailure::from_message(&refused).is_some());
    assert!(phone.tree().is_empty());
}
