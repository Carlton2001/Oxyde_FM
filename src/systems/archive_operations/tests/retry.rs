use super::*;
#[test]
fn deletion_in_several_archives_runs_again_for_the_archive_refused_only() {
    use crate::systems::archive_workspace::{mutation_operation, ArchiveWorkspace};

    let directory = tempfile::tempdir().unwrap();
    let content = tempfile::tempdir().unwrap();
    std::fs::write(content.path().join("keep.txt"), b"keep").unwrap();
    std::fs::write(content.path().join("remove.txt"), b"remove").unwrap();
    let done = directory.path().join("a.zip");
    FileOperationManager::perform_compress(
        &mutation_operation("normal"),
        vec![
            content.path().join("keep.txt"),
            content.path().join("remove.txt"),
        ],
        Some(done.clone()),
    )
    .unwrap();
    // Sorted after the first: it is reached once the first is rewritten.
    let refused = directory.path().join("b.zip");
    std::fs::write(&refused, b"not an archive").unwrap();

    let sources = vec![refused.join("remove.txt"), done.join("remove.txt")];
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let manager = FileOperationManager::new();
    let id = manager.queue_operation_on(
        runtime.handle(),
        Arc::new(HistoryManager::new()),
        FileOperation::new(FileOpType::Delete, sources, None, None),
    );
    assert!(matches!(
        runtime.block_on(finished(&manager, &id)).status,
        OpStatus::Error(_)
    ));

    let workspace = ArchiveWorkspace::open(done.clone()).unwrap();
    assert!(!workspace.root().join("remove.txt").exists());
    assert!(workspace.root().join("keep.txt").exists());
    drop(workspace);
    let retry = manager.untouched_retry(&id).unwrap();
    assert_eq!(retry.sources, vec![refused.join("remove.txt")]);
}
