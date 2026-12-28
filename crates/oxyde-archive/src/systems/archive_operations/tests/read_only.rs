use super::*;

/// Explorer and File Roller refuse to write into an archive marked read-only: a rebuilt
/// archive is another file, which would replace it without its mark.
#[test]
#[allow(clippy::permissions_set_readonly_false)]
fn an_archive_marked_read_only_is_left_as_it_is_and_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let kept = directory.path().join("kept.txt");
    std::fs::write(&kept, b"kept").unwrap();
    let archive = directory.path().join("test.zip");
    FileOperationManager::perform_compress(
        &crate::systems::archive_workspace::mutation_operation("normal"),
        vec![kept.clone()],
        Some(archive.clone()),
    )
    .unwrap();
    let before = std::fs::read(&archive).unwrap();
    let mut permissions = std::fs::metadata(&archive).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&archive, permissions.clone()).unwrap();

    let added = directory.path().join("added.txt");
    std::fs::write(&added, b"added").unwrap();
    let out = directory.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let transfer = |kind, source: PathBuf, target: PathBuf| {
        FileOperation::new(kind, vec![source], Some(target), None)
    };
    let inside = archive.join("kept.txt");
    let changes = [
        transfer(FileOpType::Copy, added.clone(), archive.clone()),
        transfer(FileOpType::Move, added.clone(), archive.clone()),
        transfer(FileOpType::Move, inside.clone(), out.clone()),
        FileOperation::new(FileOpType::Delete, vec![inside.clone()], None, None),
        FileOperation::new_archive_folder(archive.clone(), |_| "New folder".into()),
    ];
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let refused = crate::models::error::ARCHIVE_READ_ONLY;
    for change in changes {
        let kind = change.op_type.clone();
        let done = runtime.block_on(execute(Arc::new(HistoryManager::new()), change));
        let OpStatus::Error(error) = &done.status else {
            panic!("{kind:?}: {:?}", done.status);
        };
        assert!(error.contains(refused), "{kind:?}: {error}");
    }
    let renamed = runtime.block_on(crate::commands::io::rename_item_controlled(
        inside.to_string_lossy().into_owned(),
        archive.join("other.txt").to_string_lossy().into_owned(),
        "normal".into(),
        Arc::new(AtomicBool::new(false)),
    ));
    assert!(renamed.unwrap_err().to_string().contains(refused));

    assert_eq!(std::fs::read(&archive).unwrap(), before);
    assert!(std::fs::metadata(&archive)
        .unwrap()
        .permissions()
        .readonly());
    assert_eq!(std::fs::read(&added).unwrap(), b"added");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    // Nothing else lies beside the archive: neither a rebuild nor a backup.
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 4);

    // What only reads it goes on.
    let copied = transfer(FileOpType::Copy, inside, out.clone());
    let done = runtime.block_on(execute(Arc::new(HistoryManager::new()), copied));
    assert_eq!(done.status, OpStatus::Completed);
    assert_eq!(std::fs::read(out.join("kept.txt")).unwrap(), b"kept");
    permissions.set_readonly(false);
    std::fs::set_permissions(&archive, permissions).unwrap();
}
