use super::super::{number_duplicates, single};
use super::*;
use std::collections::HashMap;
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
    let rows: HashMap<usize, &Path> = sources
        .iter()
        .map(|source| &*source.path)
        .enumerate()
        .collect();
    let mut units = vec![
        single(0, "b.txt", false),
        single(1, "x.txt", false),
        single(2, "x.txt", false),
    ];
    number_duplicates(&mut units, &rows, taken);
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

/// A writable folder on exFAT, whose folders take a new creation time on each rename
/// inside them: `OXYDE_TEST_EXFAT=<folder>`.
#[test]
fn an_exfat_folder_renames_and_rolls_back_a_whole_batch() {
    let Some(folder) = std::env::var_os("OXYDE_TEST_EXFAT") else {
        return;
    };
    let root = tempfile::tempdir_in(folder).unwrap();
    let paths = ["a", "b", "c"].map(|n| root.path().join(n));
    for p in &paths {
        fs::write(p, "old").unwrap()
    }
    let sources = paths.clone().map(|p| Source::capture(p).unwrap());
    // exFAT counts creation times in hundredths of a second: a rename must fall later.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let changes = prepare(&[(0, &sources[0], "x"), (1, &sources[1], "y")]).unwrap();
    let history = HistoryManager::new();
    execute(changes, &history, &Progress::default()).unwrap();
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(crate::commands::ops::undo_last_action(&history))
        .unwrap();
    assert!(paths[0].exists() && paths[1].exists());
    // A late name stops the batch at its last row: the others are put back.
    let changes = prepare(&[
        (0, &sources[0], "x"),
        (1, &sources[1], "y"),
        (2, &sources[2], "z"),
    ])
    .unwrap();
    fs::write(root.path().join("z"), "new").unwrap();
    let failure = execute(changes, &HistoryManager::new(), &Progress::default()).unwrap_err();
    assert!(failure.left.is_empty(), "{failure:?}");
    assert!(paths.iter().all(|p| p.exists()));
}

/// Where `RENAME_NOREPLACE` is refused (NFS, sshfs, fuse2fs…), the batch is refused in
/// the preview or fails at its first rename, explained, and nothing changes:
/// `OXYDE_TEST_UNPROTECTED=<mount>[:<mount>…]`.
#[test]
fn a_file_system_without_exclusive_rename_changes_no_name() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_UNPROTECTED") else {
        return;
    };
    for mount in std::env::split_paths(&mounts) {
        let root = tempfile::tempdir_in(&mount).unwrap();
        let paths = ["a", "b"].map(|name| root.path().join(name));
        for path in &paths {
            fs::write(path, "kept").unwrap();
        }
        let [a, b] = paths.clone().map(|path| Source::capture(path).unwrap());
        match prepare(&[(0, &a, "x"), (1, &b, "y")]) {
            Err(refusals) => assert!(
                refusals
                    .iter()
                    .all(|(_, refusal)| matches!(refusal, Refusal::Unprotected)),
                "{}: {refusals:?}",
                mount.display()
            ),
            Ok(changes) => {
                let failure =
                    execute(changes, &HistoryManager::new(), &Progress::default()).unwrap_err();
                assert!(failure.unprotected(), "{}: {failure:?}", mount.display());
                assert!(failure.left.is_empty());
            }
        }
        assert!(paths.iter().all(|path| path.exists()));
        assert!(!root.path().join("x").exists() && !root.path().join("y").exists());
    }
}
