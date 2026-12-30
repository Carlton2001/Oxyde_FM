//! The room that transfers under way still take on a volume.
use super::space::pretended;
use super::*;
use crate::models::error::NotEnoughSpace;
use crate::platform::VolumeSpace;
use std::path::Path;

const MIB: u64 = 1 << 20;

fn tell(folder: &Path, volume: u64, free: u64) {
    let space = VolumeSpace {
        free,
        volume,
        compresses: false,
        shares_blocks: false,
        keeps_holes: false,
    };
    pretended::tell(folder, Some(space));
}

/// An operation queued in `manager`, but which never runs.
fn queued(manager: &FileOperationManager) -> Arc<Mutex<FileOperation>> {
    let mut op = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    op.promises.queued_in(&manager.operations);
    let id = op.id.clone();
    let op = Arc::new(Mutex::new(op));
    manager.operations.lock().unwrap().insert(id, op.clone());
    op
}

/// Compares files of these sizes, from another volume, with the room of `target`.
fn room(op: &Arc<Mutex<FileOperation>>, target: &Path, sizes: &[u64]) -> Result<(), String> {
    let target = std::fs::canonicalize(target).unwrap();
    let places: Vec<_> = (0..sizes.len())
        .map(|name| target.join(name.to_string()))
        .collect();
    let writing = space::Target {
        op,
        folder: &target,
        mounted: Vec::new(),
        is_move: false,
    };
    writing.make_room(sizes.iter().sum(), || {
        sizes
            .iter()
            .zip(&places)
            .map(|(size, place)| space::Incoming {
                source: "elsewhere/file".into(),
                volume: Some(6_002),
                size: *size,
                destination: place,
                replaces: false,
            })
    })
}

#[::core::prelude::v1::test]
fn what_another_operation_still_writes_is_no_room() {
    let (target, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    tell(target.path(), 6_001, 10 * MIB);
    tell(other.path(), 6_003, 10 * MIB);
    let manager = FileOperationManager::new();
    let first = queued(&manager);
    room(&first, target.path(), &[4 * MIB, 3 * MIB, 9]).unwrap();

    let second = queued(&manager);
    let refused = room(&second, target.path(), &[4 * MIB]).unwrap_err();
    let amounts = NotEnoughSpace::from_message(&refused).unwrap().amounts;
    let amounts = amounts.unwrap();
    assert_eq!(
        (amounts.needed, amounts.promised, amounts.free),
        (4 * MIB, 7 * MIB, 10 * MIB)
    );
    assert_eq!(amounts.missing(), MIB);
    // On another volume, or just beside it.
    room(&second, other.path(), &[4 * MIB]).unwrap();
    room(&queued(&manager), target.path(), &[3 * MIB]).unwrap();
    // Extracted from an archive.
    let mut archive = space::Announced::default();
    archive.add(4 * MIB);
    assert!(archive.check(&second, target.path()).is_err());

    // What is begun may be written already, and counts in the free space.
    first.lock().unwrap().promises.begin(4 * MIB);
    tell(target.path(), 6_001, 10 * MIB);
    room(&queued(&manager), target.path(), &[4 * MIB]).unwrap();
}

#[::core::prelude::v1::test]
fn an_operation_that_ended_promises_nothing() {
    let target = tempfile::tempdir().unwrap();
    tell(target.path(), 6_001, 10 * MIB);
    let manager = FileOperationManager::new();
    let first = queued(&manager);
    room(&first, target.path(), &[8 * MIB]).unwrap();
    assert!(room(&queued(&manager), target.path(), &[4 * MIB]).is_err());
    first.lock().unwrap().status = OpStatus::Cancelled;
    room(&queued(&manager), target.path(), &[4 * MIB]).unwrap();
}

/// What a copy has begun is no longer promised, once it is over at the latest.
#[::core::prelude::v1::test]
fn a_copy_counts_the_files_it_begins() {
    let (sources, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let items: Vec<_> = (0..3)
        .map(|name| sources.path().join(name.to_string()))
        .collect();
    for item in &items {
        std::fs::write(item, vec![1; MIB as usize]).unwrap();
    }
    tell(sources.path(), 6_002, 0);
    tell(target.path(), 6_001, 10 * MIB);
    let manager = FileOperationManager::new();
    let op = queued(&manager);
    let folder = Some(target.path().to_path_buf());
    FileOperationManager::perform_copy(&op, items, folder, false, None).unwrap();
    let last = queued(&manager);
    assert_eq!(super::super::promises::Promises::of_others(&last, 6_001), 0);
    let begun = op.lock().unwrap().promises.clone();
    assert_eq!(format!("{begun:?}").matches("6001: 3145728").count(), 1);
}

#[::core::prelude::v1::test]
fn undo_and_redo_of_a_move_between_volumes_check_the_room_first() {
    let (sources, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let item = sources.path().join("file");
    std::fs::write(&item, vec![1; 100_000]).unwrap();
    let there = target.path().join("file");
    let history = Arc::new(HistoryManager::new());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        vec![item.clone()],
        Some(target.path().to_path_buf()),
        None,
    )));
    runtime.block_on(FileOperationManager::execute_operation(history.clone(), op));
    assert!(there.exists() && !item.exists());

    let refused = |error: crate::models::CommandError| {
        let crate::models::CommandError::IoError(message) = error else {
            panic!("{error:?}")
        };
        let amounts = NotEnoughSpace::from_message(&message).unwrap().amounts;
        let amounts = amounts.unwrap();
        assert_eq!((amounts.needed, amounts.free), (100_000, 99_999));
    };
    tell(sources.path(), 6_002, 99_999);
    tell(target.path(), 6_001, 0);
    let undo = || runtime.block_on(crate::commands::ops::undo_last_action(&history));
    refused(undo().unwrap_err());
    assert!(there.exists() && !item.exists());
    tell(sources.path(), 6_002, 100_000);
    undo().unwrap();
    assert!(!there.exists() && item.exists());

    tell(target.path(), 6_001, 99_999);
    let redo = || runtime.block_on(crate::commands::ops::redo_last_action(&history));
    refused(redo().unwrap_err());
    assert!(!there.exists() && item.exists());
    // On one volume, nothing is written.
    tell(target.path(), 6_002, 0);
    redo().unwrap();
    assert!(there.exists() && !item.exists());
}

/// What an Undo stopped midway left takes the room the next one needs.
#[::core::prelude::v1::test]
fn an_undo_removes_what_the_last_one_left_before_it_looks_for_room() {
    use crate::platform::platform;
    use crate::systems::{administered_partial::Partial, path_parents::HeldParents};
    let (sources, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let item = sources.path().join("file");
    std::fs::write(&item, vec![1; 100_000]).unwrap();
    let history = Arc::new(HistoryManager::new());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        vec![item.clone()],
        Some(target.path().to_path_buf()),
        None,
    )));
    runtime.block_on(FileOperationManager::execute_operation(history.clone(), op));
    std::fs::write(&item, vec![1; 40_000]).unwrap();
    let parents = HeldParents::new(&item).unwrap();
    let place = parents.resolved_path(&item).unwrap();
    let left = platform()
        .track_source_item(parents.directory(), &place)
        .unwrap();
    let left = Partial::new(parents.directory(), &place, left);
    drop(parents);
    let mut entry = history.get_state().undo_stack.pop().unwrap();
    entry.details.undo_left.push(Arc::new(left));
    let history = HistoryManager::new();
    history.push(entry);

    tell(sources.path(), 6_002, 60_000);
    tell(target.path(), 6_001, 0);
    let undo = || runtime.block_on(crate::commands::ops::undo_last_action(&history));
    undo().unwrap_err();
    assert!(!item.exists());
    tell(sources.path(), 6_002, 100_000);
    undo().unwrap();
    assert_eq!(std::fs::read(&item).unwrap().len(), 100_000);
}
