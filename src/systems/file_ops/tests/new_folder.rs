use super::*;
use crate::models::HistoryManager;
use crate::systems::file_ops::OpStatus;
use std::path::Path;
use std::sync::atomic::Ordering;

fn archive_with_folder(directory: &Path) -> PathBuf {
    let source = directory.join("New folder");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("inside.txt"), b"inside").unwrap();
    let archive = directory.join("test.zip");
    let operation = crate::systems::archive_workspace::mutation_operation("normal");
    FileOperationManager::perform_compress(&operation, vec![source], Some(archive.clone()))
        .unwrap();
    archive
}

fn names(index: usize) -> String {
    if index == 0 {
        "New folder".into()
    } else {
        format!("New folder ({index})")
    }
}

fn run(operation: FileOperation) -> (Arc<Mutex<FileOperation>>, Arc<HistoryManager>) {
    let history = Arc::new(HistoryManager::new());
    let operation = Arc::new(Mutex::new(operation));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        operation.clone(),
    ));
    (operation, history)
}

#[test]
fn a_new_folder_takes_the_first_free_name_and_becomes_the_destination() {
    let directory = tempfile::tempdir().unwrap();
    let archive = archive_with_folder(directory.path());
    let (operation, history) = run(FileOperation::new_archive_folder(archive.clone(), names));
    let operation = operation.lock().unwrap();
    assert_eq!(operation.status, OpStatus::Completed);
    assert_eq!(
        operation.destination.as_deref(),
        Some(archive.join("New folder (1)").as_path())
    );
    // The rebuild reported its progress to the operation.
    assert!(operation.total_bytes > 0 && operation.processed_bytes > 0);
    // Folders created in archives were never undone.
    assert!(history.get_state().undo_stack.is_empty());
    let error = crate::systems::archive_workspace::create_directory(
        &archive.join("New folder (1)"),
        "normal",
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
}

#[test]
fn a_new_folder_in_a_nested_folder_of_an_archive() {
    let directory = tempfile::tempdir().unwrap();
    let archive = archive_with_folder(directory.path());
    let parent = archive.join("New folder");
    let (operation, _) = run(FileOperation::new_archive_folder(parent.clone(), names));
    let operation = operation.lock().unwrap();
    assert_eq!(operation.status, OpStatus::Completed);
    assert_eq!(
        operation.destination.as_deref(),
        Some(parent.join("New folder").as_path())
    );
}

#[test]
fn a_cancelled_new_folder_leaves_the_archive_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let archive = archive_with_folder(directory.path());
    let original = std::fs::read(&archive).unwrap();
    let operation = FileOperation::new_archive_folder(archive.clone(), names);
    operation.cancel_flag.store(true, Ordering::Relaxed);
    let (operation, _) = run(operation);
    assert_eq!(operation.lock().unwrap().status, OpStatus::Cancelled);
    assert_eq!(std::fs::read(&archive).unwrap(), original);
}

#[test]
fn waiting_for_another_edit_of_the_archive_can_be_cancelled() {
    let directory = tempfile::tempdir().unwrap();
    let archive = archive_with_folder(directory.path());
    let original = std::fs::read(&archive).unwrap();
    let locks = crate::systems::archive_workspace::mutation_locks([archive.clone()]).unwrap();
    let held = locks[0].lock().unwrap();
    let operation = FileOperation::new_archive_folder(archive.clone(), names);
    let cancel = operation.cancel_flag.clone();
    let worker = std::thread::spawn(move || run(operation).0.lock().unwrap().status.clone());
    std::thread::sleep(std::time::Duration::from_millis(200));
    cancel.store(true, Ordering::Relaxed);
    let started = std::time::Instant::now();
    assert_eq!(worker.join().unwrap(), OpStatus::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    drop(held);
    assert_eq!(std::fs::read(&archive).unwrap(), original);
}

#[test]
fn a_read_only_archive_format_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("disc.iso");
    crate::commands::archive::test_iso_image(&image);
    let (operation, _) = run(FileOperation::new_archive_folder(image, names));
    assert!(
        matches!(&operation.lock().unwrap().status, OpStatus::Error(error) if error.contains("read-only"))
    );
}
