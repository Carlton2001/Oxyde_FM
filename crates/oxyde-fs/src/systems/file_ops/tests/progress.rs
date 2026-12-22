use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn speed_graph_history_is_bounded_and_present_in_snapshots() {
    let mut operation = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    for speed in 0..75 {
        operation.record_speed(speed);
    }
    let snapshot = operation.snapshot();
    assert_eq!(snapshot.speed_history.len(), SPEED_HISTORY_LIMIT);
    assert_eq!(snapshot.speed_history.first(), Some(&10));
    assert_eq!(snapshot.speed_history.last(), Some(&74));
    assert_eq!(snapshot.speed_samples, 75);
}

#[test]
fn copy_and_archive_progress_feed_speed_graph() {
    let copy = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Copy,
        Vec::new(),
        None,
        None,
    )));
    let bytes = Arc::new(AtomicU64::new(2048));
    let files = Arc::new(AtomicUsize::new(1));
    let mut last_bytes = 0;
    let mut last_emit = std::time::Instant::now() - std::time::Duration::from_millis(600);
    let mut samples = std::collections::VecDeque::new();
    FileOperationManager::emit_progress(
        &copy,
        &bytes,
        &files,
        &mut last_bytes,
        &mut last_emit,
        &mut samples,
    );
    assert!(copy.lock().unwrap().speed_history[0] > 0);

    let archive = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Compress,
        Vec::new(),
        None,
        None,
    )));
    archive.lock().unwrap().speed_sample_at =
        Some(std::time::Instant::now() - std::time::Duration::from_millis(600));
    FileOperationManager::archive_progress(&archive, 2048);
    assert!(archive.lock().unwrap().speed_history[0] > 0);
}

#[test]
fn copy_uses_parallel_workers_only_for_many_small_files() {
    // Rotational or unknown storage: unchanged conservative rule.
    assert_eq!(FileOperationManager::copy_worker_count(0, 0, 8, false), 1);
    assert_eq!(
        FileOperationManager::copy_worker_count(3, 3 * 1024 * 1024, 8, false),
        1
    );
    assert_eq!(
        FileOperationManager::copy_worker_count(8, 8 * 1024 * 1024, 8, false),
        4
    );
    assert_eq!(
        FileOperationManager::copy_worker_count(8, 8 * 64 * 1024 * 1024, 8, false),
        1
    );
}

#[test]
fn solid_state_copy_parallelizes_large_and_few_files_within_core_bounds() {
    assert_eq!(
        FileOperationManager::copy_worker_count(1, 1 << 30, 8, true),
        1
    );
    assert_eq!(
        FileOperationManager::copy_worker_count(2, 2 << 30, 8, true),
        4
    );
    assert_eq!(
        FileOperationManager::copy_worker_count(8, 8 * 64 * 1024 * 1024, 8, true),
        4
    );
    assert_eq!(
        FileOperationManager::copy_worker_count(8, 8 * 64 * 1024 * 1024, 1, true),
        2
    );
}

#[test]
fn a_copy_and_a_renamed_move_end_with_all_their_bytes_verified() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("large"), vec![3u8; 9 << 20]).unwrap();
    std::fs::write(source.join("small"), b"small").unwrap();
    let size = (9 << 20) + 5;
    let copies = root.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let copy = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Copy,
        vec![source.clone()],
        Some(copies.clone()),
        None,
    )));
    FileOperationManager::perform_copy(&copy, vec![source.clone()], Some(copies), false, None)
        .unwrap();
    let locked = copy.lock().unwrap();
    let stages = &locked.copy_stages;
    assert_eq!((stages.verified(), locked.verification_total), (size, size));
    assert_eq!(stages.stage(), None);
    drop(locked);

    // Its sources read back too, a move verifies twice its bytes.
    let moved = root.path().join("moved");
    std::fs::create_dir(&moved).unwrap();
    let source = root.path().join("copies").join("source");
    let files: Vec<_> = ["large", "small"].map(|name| source.join(name)).into();
    let operation = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        files.clone(),
        Some(moved.clone()),
        None,
    )));
    FileOperationManager::perform_copy(&operation, files, Some(moved), true, None).unwrap();
    let locked = operation.lock().unwrap();
    let stages = &locked.copy_stages;
    assert_eq!(
        (stages.verified(), locked.verification_total),
        (2 * size, 2 * size)
    );
    assert_eq!(stages.stage(), None);
}
