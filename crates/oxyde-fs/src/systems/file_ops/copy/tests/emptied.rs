use super::super::super::item_outcomes::hold_copy;
use super::super::super::{ItemOutcome, OpStatus};
use super::*;
use crate::models::transaction::HistoryDirectoryIdentity;
use std::fs;

struct Stopped {
    op: Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    target: PathBuf,
    _root: tempfile::TempDir,
}

/// `first/a/one.txt` goes, then the operation is cancelled while `second/b/deep/two.txt` is
/// written. `hollow` holds nothing.
fn stopped(op_type: FileOpType) -> Stopped {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    let sources = ["first", "second", "hollow"].map(|name| source.join(name));
    fs::create_dir_all(sources[0].join("a")).unwrap();
    fs::create_dir_all(sources[1].join("b/deep")).unwrap();
    fs::create_dir_all(sources[1].join("empty")).unwrap();
    fs::create_dir(&sources[2]).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(sources[0].join("a/one.txt"), vec![1; 4096]).unwrap();
    let held = sources[1].join("b").join("deep").join("two.txt");
    fs::write(&held, vec![2; 4096]).unwrap();
    let is_move = op_type == FileOpType::Move;
    let operation = FileOperation::new(op_type, sources.to_vec(), Some(target.clone()), None);
    let (id, cancel) = (operation.id.clone(), operation.cancel_flag.clone());
    let op = Arc::new(Mutex::new(operation));
    let hold = hold_copy(&id, &held);
    let worker = {
        let (op, sources, target) = (op.clone(), sources.to_vec(), target.clone());
        std::thread::spawn(move || {
            FileOperationManager::perform_copy(&op, sources, Some(target), is_move, None)
        })
    };
    hold.wait_arrival();
    assert!(target.join("second/b/deep").is_dir());
    cancel.store(true, Ordering::Relaxed);
    hold.release();
    let error = worker.join().unwrap().unwrap_err();
    FileOperationManager::finish_status(&mut op.lock().unwrap(), OpStatus::Error(error));
    Stopped {
        op,
        sources: sources.to_vec(),
        target,
        _root: root,
    }
}

#[test]
fn a_cancelled_copy_removes_the_folders_it_filled_with_nothing() {
    let Stopped {
        op,
        sources,
        target,
        _root,
    } = stopped(FileOpType::Copy);
    assert!(target.join("first/a/one.txt").is_file());
    assert!(!target.join("second").exists());
    // Done, and a Retry would not copy it again.
    assert!(target.join("hollow").is_dir());
    assert!(sources[1].join("b/deep/two.txt").is_file());
    assert!(sources[1].join("empty").is_dir());

    let operation = op.lock().unwrap();
    assert_eq!(operation.status, OpStatus::Cancelled);
    let mut left = operation.created_dirs.clone();
    left.sort();
    // As the destination is held.
    let target = fs::canonicalize(&target).unwrap();
    let first = target.join("first");
    assert_eq!(
        left,
        [first.clone(), first.join("a"), target.join("hollow")]
    );
    let proofs = operation.copied_directory_identities.iter();
    assert_eq!(proofs.count(), left.len());
    let outcomes = operation.snapshot_item_outcomes();
    assert_eq!(outcomes[&sources[0]], ItemOutcome::Completed);
    assert_eq!(outcomes[&sources[1]], ItemOutcome::Interrupted);
    assert_eq!(outcomes[&sources[2]], ItemOutcome::Completed);
}

#[test]
fn a_cancelled_move_removes_the_folders_whose_sources_are_still_there() {
    // Renamed whole on one volume: an item already there makes it go item by item.
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source/folder");
    let target = root.path().join("target");
    fs::create_dir_all(source.join("gone")).unwrap();
    fs::create_dir_all(source.join("waiting")).unwrap();
    for place in ["folder", "folder/gone", "folder/waiting", "folder/theirs"] {
        fs::create_dir_all(target.join(place)).unwrap();
    }
    fs::write(target.join("folder/theirs/file.txt"), b"theirs").unwrap();
    let mut operation = FileOperation::new(
        FileOpType::Move,
        vec![source.clone()],
        Some(target.clone()),
        None,
    );
    operation.item_plan(&source, target.join("folder"), 3, false, true);
    // Its source went without the move knowing.
    fs::create_dir(target.join("folder/lost")).unwrap();
    fs::create_dir(source.join("theirs")).unwrap();
    for name in [
        "folder/gone",
        "folder/lost",
        "folder/waiting",
        "folder/theirs",
    ] {
        let place = target.join(name);
        let proof = proof(&place);
        operation.created_dirs.push(place.clone());
        operation.copied_directory_identities.push((place, proof));
    }
    operation
        .moved_dirs
        .push((source.join("gone"), target.join("folder/gone")));
    let op = Arc::new(Mutex::new(operation));

    FileOperationManager::remove_emptied_directories(&op);
    assert!(target.join("folder/waiting").is_dir(), "not cancelled");

    let cancel = op.lock().unwrap().cancel_flag.clone();
    cancel.store(true, Ordering::Relaxed);
    FileOperationManager::remove_emptied_directories(&op);
    assert!(target.join("folder/gone").is_dir(), "its source is gone");
    assert!(target.join("folder/lost").is_dir(), "its source is gone");
    assert!(!target.join("folder/waiting").exists());
    assert!(target.join("folder/theirs/file.txt").is_file());
    let left = op.lock().unwrap().created_dirs.clone();
    let places = ["folder/gone", "folder/lost", "folder/theirs"].map(|name| target.join(name));
    assert_eq!(left, places);
}

fn proof(folder: &Path) -> HistoryDirectoryIdentity {
    let parents = HeldParents::new(folder).unwrap();
    let file = platform()
        .track_operation_directory(parents.directory(), folder)
        .unwrap();
    HistoryDirectoryIdentity::from_file(&file).unwrap()
}

#[test]
fn another_empty_folder_of_the_same_name_stays() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let expected = proof(&folder).snapshot().unwrap();
    fs::rename(&folder, root.path().join("aside")).unwrap();
    fs::create_dir(&folder).unwrap();
    assert!(remove_empty(&folder, expected).is_err());
    assert!(folder.is_dir());
    assert!(root.path().join("aside").is_dir());
}

#[test]
fn what_another_program_put_in_an_empty_folder_stays() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let expected = proof(&folder).snapshot().unwrap();
    fs::write(folder.join("theirs.txt"), b"theirs").unwrap();
    let error = remove_empty(&folder, expected).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::DirectoryNotEmpty);
    assert_eq!(fs::read(folder.join("theirs.txt")).unwrap(), b"theirs");
}

#[test]
fn an_item_that_leaves_nothing_in_the_folder_it_merged_into_is_not_partial() {
    let root = tempfile::tempdir().unwrap();
    let [with, without] = ["with", "without"].map(|name| root.path().join("source").join(name));
    let target = root.path().join("target");
    let mut operation = FileOperation::new(
        FileOpType::Copy,
        vec![with.clone(), without.clone()],
        Some(target.clone()),
        None,
    );
    for source in [&with, &without] {
        let merged = target.join(source.file_name().unwrap());
        operation.item_plan(source, merged.clone(), 2, false, false);
        operation.item_started(source);
        let created = merged.join("new");
        fs::create_dir_all(&created).unwrap();
        operation.item_directory_created(&created);
        operation.created_dirs.push(created.clone());
        operation
            .copied_directory_identities
            .push((created.clone(), proof(&created)));
    }
    operation.created_files.push(target.join("with/file.txt"));
    operation.execution_started = true;
    operation.cancel_flag.store(true, Ordering::Relaxed);
    let op = Arc::new(Mutex::new(operation));
    FileOperationManager::remove_emptied_directories(&op);
    assert!(target.join("without").is_dir(), "it was there before");
    let mut operation = op.lock().unwrap();
    operation.status = OpStatus::Cancelled;
    let outcomes = operation.snapshot_item_outcomes();
    assert_eq!(outcomes[&with], ItemOutcome::Partial);
    assert_eq!(outcomes[&without], ItemOutcome::Interrupted);
}
