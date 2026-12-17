use super::*;
#[test]
fn batch_rename_real_files_undo_redo() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("a.txt");
    let b = root.path().join("b.txt");
    let c = root.path().join("c.txt");
    fs::write(&a, "A").unwrap();
    fs::write(&b, "B").unwrap();
    let sources = [
        Source::capture(a.clone()).unwrap(),
        Source::capture(b.clone()).unwrap(),
    ];
    let changes = prepare(&[(0, &sources[0], "b.txt"), (1, &sources[1], "c.txt")]).unwrap();
    let history = HistoryManager::new();
    execute(changes, &history, &Progress::default()).unwrap();
    assert_eq!(fs::read(&b).unwrap(), b"A");
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    rt.block_on(crate::commands::ops::undo_last_action(&history))
        .unwrap();
    assert_eq!(fs::read(&a).unwrap(), b"A");
    assert_eq!(fs::read(&b).unwrap(), b"B");
    rt.block_on(crate::commands::ops::redo_last_action(&history))
        .unwrap();
    assert_eq!(fs::read(c).unwrap(), b"B");
}
#[test]
fn batch_rename_late_destination_rolls_back() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|n| root.path().join(n));
    for p in &paths {
        fs::write(p, "old").unwrap()
    }
    let [a, b] = paths.map(|p| Source::capture(p).unwrap());
    let changes = prepare(&[(0, &a, "x"), (1, &b, "y")]).unwrap();
    fs::write(root.path().join("y"), "new").unwrap();
    assert!(execute(changes, &HistoryManager::new(), &Progress::default()).is_err());
    assert_eq!(fs::read(a.path).unwrap(), b"old");
    assert_eq!(fs::read(root.path().join("y")).unwrap(), b"new");
}

#[test]
fn nested_directories_and_files_can_be_undone() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("folder");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("old.txt");
    fs::write(&file, b"proof").unwrap();
    let folder = Source::capture(dir.clone()).unwrap();
    let child = Source::capture(file.clone()).unwrap();
    let changes = prepare(&[(0, &folder, "renamed"), (1, &child, "new.txt")]).unwrap();
    let history = HistoryManager::new();
    execute(changes, &history, &Progress::default()).unwrap();
    assert_eq!(
        fs::read(root.path().join("renamed/new.txt")).unwrap(),
        b"proof"
    );
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(crate::commands::ops::undo_last_action(&history))
        .unwrap();
    assert_eq!(fs::read(file).unwrap(), b"proof");
}

#[test]
fn replacement_between_preview_and_apply_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path().join("old.txt");
    fs::write(&p, b"initial").unwrap();
    let a = Source::capture(p.clone()).unwrap();
    let changes = prepare(&[(0, &a, "new.txt")]).unwrap();
    fs::rename(&p, root.path().join("away.txt")).unwrap();
    fs::write(&p, b"another").unwrap();
    assert!(execute(changes, &HistoryManager::new(), &Progress::default()).is_err());
    assert_eq!(fs::read(p).unwrap(), b"another");
}
#[cfg(windows)]
#[test]
fn batch_rename_case_only_on_windows() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path().join("OLD.TXT");
    fs::write(&p, b"Proof").unwrap();
    let a = Source::capture(p).unwrap();
    let changes = prepare(&[(0, &a, "old.txt")]).unwrap();
    execute(changes, &HistoryManager::new(), &Progress::default()).unwrap();
    assert_eq!(
        fs::read_dir(root.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .file_name(),
        "old.txt"
    );
}

#[test]
fn duplicates_take_free_numbers_and_freed_names() {
    let root = tempfile::tempdir().unwrap();
    let sources = ["a.txt", "b.txt", "c.txt"].map(|name| {
        fs::write(root.path().join(name), name).unwrap();
        Source::capture(root.path().join(name)).unwrap()
    });
    fs::write(root.path().join("x (1).txt"), "taken").unwrap();
    let rows: HashMap<usize, &Source> = sources.iter().enumerate().collect();
    let mut units = vec![
        single(0, "b.txt", false),
        single(1, "x.txt", false),
        single(2, "x.txt", false),
    ];
    number_duplicates(&mut units, &rows);
    let stems: Vec<_> = units.iter().map(|unit| unit.stem.as_str()).collect();
    assert_eq!(stems, ["b", "x", "x (2)"]);
}

#[test]
fn a_stopped_batch_renames_nothing_and_is_counted_while_running() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a.txt");
    fs::write(&path, "A").unwrap();
    let source = Source::capture(path.clone()).unwrap();
    let changes = prepare(&[(0, &source, "b.txt")]).unwrap();
    let progress = Arc::new(Progress::default());
    let registered = Registered::new(&progress);
    assert!(running_batches() > 0);
    progress.cancel();
    let history = HistoryManager::new();
    let failure = execute(changes, &history, &progress).unwrap_err();
    assert!(failure.cancelled() && failure.left.is_empty());
    drop(registered);
    assert!(path.exists());
}
