use super::*;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

fn move_operation(source: &Path, target: &Path) -> Arc<Mutex<FileOperation>> {
    Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        vec![source.to_path_buf()],
        Some(target.to_path_buf()),
        None,
    )))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn identity(path: &Path) -> crate::platform::FileIdentity {
    let parents = crate::systems::path_parents::HeldParents::new(path).unwrap();
    let file = crate::platform::platform()
        .track_source_item(parents.directory(), &parents.resolved_path(path).unwrap())
        .unwrap();
    crate::platform::platform().file_identity(&file).unwrap()
}

/// `album` with a subfolder, a file and its alternate stream, beside `target`.
fn album(root: &Path) -> (PathBuf, PathBuf) {
    let album = root.join("album");
    let target = root.join("target");
    std::fs::create_dir_all(album.join("trip")).unwrap();
    std::fs::create_dir(&target).unwrap();
    std::fs::write(album.join("trip/photo.jpg"), b"photo").unwrap();
    std::fs::write(album.join("trip/photo.jpg:mark"), b"stream").unwrap();
    std::fs::write(album.join("notes.txt"), b"notes").unwrap();
    (album, target)
}

fn assert_moved_intact(moved: &Path) {
    assert_eq!(
        std::fs::read(moved.join("trip/photo.jpg")).unwrap(),
        b"photo"
    );
    assert_eq!(
        std::fs::read(moved.join("trip/photo.jpg:mark")).unwrap(),
        b"stream"
    );
    assert_eq!(std::fs::read(moved.join("notes.txt")).unwrap(), b"notes");
}

/// How many folders the last operation moved whole.
fn renamed_dirs(history: &HistoryManager) -> usize {
    let state = history.get_state();
    let renamed = state.undo_stack[0].details.renamed_dirs.as_ref();
    renamed.unwrap().len()
}

#[::core::prelude::v1::test]
fn a_folder_is_moved_whole_on_its_volume_and_undo_and_redo_rename_it_back_and_forth() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = album(root.path());
    let moved = target.join("album");
    let folder = identity(&source);
    let history = Arc::new(HistoryManager::new());
    let op = move_operation(&source, &target);
    let runtime = runtime();
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
    assert_eq!(renamed_dirs(&history), 1);
    assert!(!source.exists());
    // The same folder, not a recreated one.
    assert_eq!(identity(&moved), folder);
    assert_moved_intact(&moved);

    runtime
        .block_on(crate::commands::ops::undo_last_action(&history))
        .unwrap();
    assert!(!moved.exists());
    assert_eq!(identity(&source), folder);
    assert_moved_intact(&source);
    runtime
        .block_on(crate::commands::ops::redo_last_action(&history))
        .unwrap();
    assert!(!source.exists());
    assert_eq!(identity(&moved), folder);
}

#[::core::prelude::v1::test]
fn a_folder_holding_an_open_item_moves_item_by_item_and_is_undone() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = album(root.path());
    let moved = target.join("album");
    let folder = identity(&source);
    // A program that lets its file be renamed still keeps Windows from renaming a folder
    // above it.
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(source.join("notes.txt"))
        .unwrap();
    let history = Arc::new(HistoryManager::new());
    let op = move_operation(&source, &target);
    let runtime = runtime();
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    drop(open);
    {
        let op = op.lock().unwrap();
        assert_eq!(op.status, OpStatus::Completed);
        assert_eq!(renamed_dirs(&history), 0);
        assert_eq!((op.processed_files, op.total_files), (2, 2));
        assert_eq!((op.processed_bytes, op.total_bytes), (10, 10));
    }
    assert!(!source.exists());
    assert_ne!(identity(&moved), folder);
    assert_moved_intact(&moved);

    runtime
        .block_on(crate::commands::ops::undo_last_action(&history))
        .unwrap();
    assert!(!moved.exists());
    assert_moved_intact(&source);
}

#[::core::prelude::v1::test]
fn a_file_in_use_stays_in_place_with_its_folder_and_loses_nothing() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = album(root.path());
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(source.join("trip/photo.jpg"))
        .unwrap();
    let op = move_operation(&source, &target);
    let error = FileOperationManager::perform_copy(
        &op,
        vec![source.clone()],
        Some(target.clone()),
        true,
        None,
    )
    .unwrap_err();
    assert!(error.contains("photo.jpg"), "{error}");
    drop(open);
    assert_eq!(
        std::fs::read(source.join("trip/photo.jpg")).unwrap(),
        b"photo"
    );
    // Whichever side the other file reached, it exists once and whole.
    let notes = [source.join("notes.txt"), target.join("album/notes.txt")];
    let kept: Vec<_> = notes.iter().filter(|path| path.exists()).collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(kept[0]).unwrap(), b"notes");
}

#[::core::prelude::v1::test]
fn a_folder_merged_into_an_existing_one_still_moves_item_by_item() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = album(root.path());
    std::fs::create_dir(target.join("album")).unwrap();
    std::fs::write(target.join("album/old.jpg"), b"old").unwrap();
    let existing = identity(&target.join("album"));
    let resolutions = HashMap::from([(
        source.to_string_lossy().into_owned(),
        ConflictAction::Replace,
    )]);
    let op = move_operation(&source, &target);
    FileOperationManager::perform_copy(
        &op,
        vec![source.clone()],
        Some(target.clone()),
        true,
        Some(resolutions),
    )
    .unwrap();
    assert_eq!(identity(&target.join("album")), existing);
    assert_eq!(std::fs::read(target.join("album/old.jpg")).unwrap(), b"old");
    assert_moved_intact(&target.join("album"));
    assert!(!source.exists());
    assert!(op.lock().unwrap().renamed_dirs.is_empty());
}

/// exFAT identifies a folder by its entry in its parent, which a move changes:
/// `OXYDE_TEST_EXFAT=<folder>`.
#[::core::prelude::v1::test]
fn a_folder_moved_whole_on_exfat_is_undone_and_redone_again_and_again() {
    let Some(folder) = std::env::var_os("OXYDE_TEST_EXFAT") else {
        return;
    };
    let root = tempfile::Builder::new()
        .prefix("oxyde-move-")
        .tempdir_in(folder)
        .unwrap();
    let source = root.path().join("album");
    let target = root.path().join("target");
    let moved = target.join("album");
    std::fs::create_dir_all(source.join("trip")).unwrap();
    std::fs::create_dir(&target).unwrap();
    std::fs::write(source.join("trip/photo.jpg"), b"photo").unwrap();
    let history = Arc::new(HistoryManager::new());
    let op = move_operation(&source, &target);
    let runtime = runtime();
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    assert_eq!(renamed_dirs(&history), 1);
    for _ in 0..3 {
        assert!(!source.exists());
        assert_eq!(
            std::fs::read(moved.join("trip/photo.jpg")).unwrap(),
            b"photo"
        );
        runtime
            .block_on(crate::commands::ops::undo_last_action(&history))
            .unwrap();
        assert!(!moved.exists());
        assert_eq!(
            std::fs::read(source.join("trip/photo.jpg")).unwrap(),
            b"photo"
        );
        runtime
            .block_on(crate::commands::ops::redo_last_action(&history))
            .unwrap();
    }
}

/// Folders beside each other share the guards of their parent, let go at the next parent.
#[::core::prelude::v1::test]
fn folders_of_several_parents_are_moved_whole_and_their_parents_let_go() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let parents = ["one", "two"].map(|name| root.path().join(name));
    let sources: Vec<_> = (0..6)
        .map(|index| parents[index / 3].join(format!("{index}")))
        .collect();
    for source in &sources {
        std::fs::create_dir_all(source.join("below")).unwrap();
        std::fs::write(source.join("file.txt"), b"content").unwrap();
    }
    let folders: Vec<_> = sources.iter().map(|source| identity(source)).collect();
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        sources.clone(),
        Some(target.clone()),
        None,
    )));
    let history = Arc::new(HistoryManager::new());
    runtime().block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
    assert_eq!(renamed_dirs(&history), sources.len());
    for (source, folder) in sources.iter().zip(folders) {
        let moved = target.join(source.file_name().unwrap());
        assert!(!source.exists());
        assert_eq!(identity(&moved), folder);
        assert_eq!(std::fs::read(moved.join("file.txt")).unwrap(), b"content");
    }
    for folder in parents.iter().chain([&target]) {
        std::fs::rename(folder, folder.with_extension("renamed")).unwrap();
    }
}
