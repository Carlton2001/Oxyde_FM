//! A copy that shares its source's blocks (Btrfs, XFS) is proved by the state of both
//! files instead of a hash. Elsewhere these copies are read, and each test says what
//! differs.
use super::*;
use crate::commands::ops::{redo_last_action, undo_last_action};
use crate::models::TransactionDetails;
use crate::systems::history_move::HASH_BYTES;
use std::fs::{File, FileTimes, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const SIZE: usize = 300_000;

struct Copied {
    root: tempfile::TempDir,
    source: PathBuf,
    copy: PathBuf,
    history: Arc<HistoryManager>,
    runtime: tokio::runtime::Runtime,
    /// Whether the volume shares blocks.
    shared: bool,
}

fn shares_blocks(folder: &Path) -> bool {
    let (from, to) = (folder.join("probe"), folder.join("probe-clone"));
    std::fs::write(&from, vec![1u8; 8192]).unwrap();
    let shared =
        rustix::fs::ioctl_ficlone(File::create(&to).unwrap(), File::open(&from).unwrap()).is_ok();
    std::fs::remove_file(from).unwrap();
    std::fs::remove_file(to).unwrap();
    shared
}

fn run(
    kind: FileOpType,
    source: &Path,
    target: &Path,
) -> (Arc<HistoryManager>, TransactionDetails) {
    let history = Arc::new(HistoryManager::new());
    let op = Arc::new(Mutex::new(FileOperation::new(
        kind,
        vec![source.to_path_buf()],
        Some(target.to_path_buf()),
        None,
    )));
    runtime().block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
    let details = history.get_state().undo_stack[0].details.clone();
    (history, details)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// A file copied into another folder of its volume.
fn copied() -> Copied {
    let root = tempfile::tempdir().unwrap();
    let shared = shares_blocks(root.path());
    let source = root.path().join("source.bin");
    let target = root.path().join("target");
    std::fs::write(&source, vec![7u8; SIZE]).unwrap();
    std::fs::create_dir(&target).unwrap();
    let (history, done) = run(FileOpType::Copy, &source, &target);
    assert_eq!(done.shared_copies.unwrap().len(), usize::from(shared));
    assert_eq!(done.copied_file_hashes.unwrap().len(), usize::from(!shared));
    Copied {
        copy: target.join("source.bin"),
        root,
        source,
        history,
        runtime: runtime(),
        shared,
    }
}

impl Copied {
    /// Undoes, and returns the bytes it read to prove the copy.
    fn undo(&self) -> Result<u64, crate::models::CommandError> {
        HASH_BYTES.with(|bytes| bytes.set(0));
        self.runtime.block_on(undo_last_action(&self.history))?;
        Ok(HASH_BYTES.with(|bytes| bytes.get()))
    }
    fn redo(&self) -> Result<(), crate::models::CommandError> {
        self.runtime
            .block_on(redo_last_action(&self.history))
            .map(|_| ())
    }
    fn stacks(&self) -> (usize, usize) {
        let state = self.history.get_state();
        (state.undo_stack.len(), state.redo_stack.len())
    }
    /// The copy alone in its folder, with those bytes: a refused Undo left nothing behind.
    fn assert_kept(&self, content: &[u8]) {
        assert_eq!(std::fs::read(&self.copy).unwrap(), content);
        let folder = self.copy.parent().unwrap();
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
        assert_eq!(self.stacks(), (1, 0));
    }
}

/// Other bytes of the same length, then the modification date put back.
fn rewrite_unnoticed(path: &Path) {
    let modified = std::fs::metadata(path).unwrap().modified().unwrap();
    std::fs::write(path, vec![8u8; SIZE]).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();
}

fn touch(path: &Path) {
    std::fs::set_permissions(path, Permissions::from_mode(0o600)).unwrap();
}

#[::core::prelude::v1::test]
fn a_copy_is_undone_and_redone_again_and_again_with_the_fewest_reads() {
    let copied = copied();
    // Never for shared blocks; once elsewhere, whatever Undo then does with the file.
    let read = if copied.shared { 0 } else { SIZE as u64 };
    for _ in 0..3 {
        assert_eq!(copied.undo().unwrap(), read);
        assert!(!copied.copy.exists());
        assert_eq!(copied.stacks(), (0, 1));
        copied.redo().unwrap();
        copied.assert_kept(&vec![7u8; SIZE]);
    }
    // The source is not needed while nothing touched the copy.
    std::fs::remove_file(&copied.source).unwrap();
    assert_eq!(copied.undo().unwrap(), read);
    assert!(!copied.copy.exists());
}

#[::core::prelude::v1::test]
fn undo_keeps_a_copy_written_since_even_with_its_date_put_back() {
    let copied = copied();
    rewrite_unnoticed(&copied.copy);
    assert!(copied.undo().is_err());
    copied.assert_kept(&vec![8u8; SIZE]);
}

#[::core::prelude::v1::test]
fn undo_compares_a_touched_copy_with_its_source() {
    let copied = copied();
    touch(&copied.copy);
    let aside = copied.root.path().join("aside");
    std::fs::rename(&copied.copy, &aside).unwrap();
    std::fs::rename(&aside, &copied.copy).unwrap();
    let read = if copied.shared { 2 * SIZE } else { SIZE } as u64;
    assert_eq!(copied.undo().unwrap(), read);
    assert!(!copied.copy.exists());
    assert!(copied.source.exists());
}

#[::core::prelude::v1::test]
fn undo_keeps_a_touched_copy_when_its_source_no_longer_proves_it() {
    for change in [
        rewrite_unnoticed as fn(&Path),
        touch,
        |path| std::fs::remove_file(path).unwrap(),
        |path| {
            // The same bytes under the same name, in a file history does not know.
            let other = path.with_extension("other");
            std::fs::copy(path, &other).unwrap();
            std::fs::rename(other, path).unwrap();
        },
    ] {
        let copied = copied();
        touch(&copied.copy);
        change(&copied.source);
        if copied.shared {
            assert!(copied.undo().is_err());
            copied.assert_kept(&vec![7u8; SIZE]);
        } else {
            // The hash is enough.
            copied.undo().unwrap();
            assert!(!copied.copy.exists());
        }
    }
}

#[::core::prelude::v1::test]
fn redo_refuses_a_source_changed_since_the_copy() {
    let copied = copied();
    copied.undo().unwrap();
    rewrite_unnoticed(&copied.source);
    assert!(copied.redo().is_err());
    assert!(!copied.copy.exists());
    assert_eq!(copied.stacks(), (0, 1));
}

#[::core::prelude::v1::test]
fn redo_accepts_a_touched_source_only_with_a_hash() {
    let copied = copied();
    copied.undo().unwrap();
    touch(&copied.source);
    assert_eq!(copied.redo().is_err(), copied.shared);
    assert_eq!(copied.copy.exists(), !copied.shared);
}

/// Btrfs only: subvolumes share blocks but refuse a rename from one to the other.
#[::core::prelude::v1::test]
fn a_move_between_subvolumes_is_undone_and_redone() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    let made = std::process::Command::new("btrfs")
        .args(["subvolume", "create"])
        .arg(&volume)
        .output();
    if !made.is_ok_and(|made| made.status.success()) {
        return;
    }
    let source = root.path().join("source.bin");
    std::fs::write(&source, vec![7u8; SIZE]).unwrap();
    let moved = volume.join("source.bin");
    let (history, done) = run(FileOpType::Move, &source, &volume);
    assert_eq!(done.shared_copies.unwrap().len(), 1);
    let runtime = runtime();
    for _ in 0..2 {
        assert!(!source.exists());
        assert_eq!(std::fs::read(&moved).unwrap(), vec![7u8; SIZE]);
        runtime.block_on(undo_last_action(&history)).unwrap();
        assert!(!moved.exists());
        assert_eq!(std::fs::read(&source).unwrap(), vec![7u8; SIZE]);
        runtime.block_on(redo_last_action(&history)).unwrap();
    }
}
