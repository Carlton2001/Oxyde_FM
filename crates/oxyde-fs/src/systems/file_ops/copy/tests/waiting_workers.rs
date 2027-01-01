use super::super::super::failures::Asked;
use super::super::super::FileOpType;
use super::*;
use std::time::Duration;

/// The failure of another worker was only told on Resume or Cancel.
#[test]
fn a_worker_waiting_for_resume_ends_when_another_one_failed() {
    let root = tempfile::tempdir().unwrap();
    let operation = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Copy,
        Vec::new(),
        Some(root.path().to_path_buf()),
        None,
    )));
    let destination_tree = Arc::new(DestinationTree::new(root.path()).unwrap());
    let rules = platform()
        .file_name_rules(destination_tree.directory())
        .unwrap();
    let copy_stages = operation.lock().unwrap().copy_stages.clone();
    let pause = Arc::new(AtomicBool::new(true));
    let error_share = Arc::new(Mutex::new(None));
    let inputs = CopyWorkerInputs {
        thread_idx: 0,
        num_tasks: 1,
        is_move: false,
        files: Arc::default(),
        names: GivenNames::new("copy", rules),
        processed_bytes: Arc::default(),
        processed_files: Arc::default(),
        cancel: Arc::default(),
        pause: pause.clone(),
        turbo: Arc::new(AtomicBool::new(true)),
        idx: Arc::default(),
        idle: Arc::default(),
        error_share: error_share.clone(),
        operation: operation.clone(),
        destination_tree,
        deferred_moves: None,
        recovery_target: None,
        copy_stages,
        durability: Arc::default(),
        failures: Failures::new(&operation, root.path(), None, Asked::All),
    };
    let taken = inputs.idx.clone();
    let (ended, end) = std::sync::mpsc::channel();
    std::thread::spawn(move || ended.send(FileOperationManager::run_copy_worker(inputs)));
    // Its file taken, the worker waits.
    while taken.load(Ordering::Relaxed) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(end.recv_timeout(Duration::from_millis(250)).is_err());
    *error_share.lock().unwrap() = Some("another worker failed".to_string());
    end.recv_timeout(Duration::from_secs(10))
        .expect("still waiting for Resume")
        .unwrap();
    assert!(pause.load(Ordering::Relaxed));
}
