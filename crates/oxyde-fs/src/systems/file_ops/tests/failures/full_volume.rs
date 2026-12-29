//! Volumes without enough room, before a transfer and on its way.
use super::*;
use crate::models::error::NotEnoughSpace;
use crate::platform::VolumeSpace;
use crate::systems::file_ops::space::pretended;

fn tell(folder: &Path, free: u64) {
    let space = VolumeSpace {
        free,
        volume: 7_001,
        compresses: false,
        shares_blocks: false,
        keeps_holes: false,
    };
    pretended::tell(folder, Some(space));
}

fn amounts(item: &FailedItem) -> Option<(u64, u64)> {
    let missing = NotEnoughSpace::from_message(&item.cause).expect(&item.cause);
    missing
        .amounts
        .map(|amounts| (amounts.needed, amounts.free))
}

/// Ten photos of 5000 bytes, and two of one byte.
const ALBUM: u64 = 50_002;

#[test]
fn a_transfer_too_large_asks_before_its_first_effect() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let album = Album::here();
        let target = album.target.path();
        let expected = content(&album.root.path().join("album"));
        // Merged, a folder is not renamed whole.
        fs::create_dir(target.join("album")).unwrap();
        tell(target, 20_000);
        let mut free = 20_000;
        let run = run(album.operation(kind.clone()), |item| {
            assert!(content(&target.join("album")).is_empty());
            assert_eq!(content(&album.root.path().join("album")), expected);
            assert!(item.retry && !item.others);
            assert_eq!(amounts(item), Some((ALBUM, free)));
            // Not enough yet, then just what the photos take.
            free += 15_000;
            tell(target, free);
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.asked.len(), 2);
        assert_eq!(run.operation.status, OpStatus::Completed, "{kind:?}");
        assert_eq!(content(&target.join("album")), expected);
        let moved = !album.root.path().join("album").exists();
        assert_eq!(moved, kind == FileOpType::Move);
        undo(&run);
        assert_eq!(content(&album.root.path().join("album")), expected);
        assert!(content(&target.join("album")).is_empty());
    }
}

#[test]
fn a_transfer_goes_on_anyway_until_the_volume_is_full() {
    let album = Album::here();
    let (source, target) = (album.root.path().join("album"), album.target.path());
    fs::write(source.join("large.jpg"), vec![7; 300_000]).unwrap();
    let expected = content(&source);
    // A server that compresses does not say so.
    tell(target, 20_000);
    pretended::fill(target, 100_000);
    let mut offered = Vec::new();
    let run = run(album.operation(FileOpType::Copy), |item| {
        offered.push(item.anyway);
        if item.anyway {
            return Some(FailureAnswer::Anyway);
        }
        // Really full: what it tells no longer decides.
        assert!(item.source.ends_with("large.jpg"));
        assert!(!content(&target.join("album")).contains_key(Path::new("large.jpg")));
        pretended::fill(target, u64::MAX);
        Some(FailureAnswer::Retry)
    });
    assert_eq!(offered, [true, false]);
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(content(&target.join("album")), expected);
}

#[test]
fn nothing_is_done_without_the_room() {
    let album = Album::here();
    let before = content(album.root.path());
    fs::create_dir(album.target.path().join("album")).unwrap();
    let there = content(album.target.path());
    tell(album.target.path(), 20_000);
    let cancelled = run(album.operation(FileOpType::Move), |_| None);
    assert_eq!(cancelled.operation.status, OpStatus::Cancelled);
    assert_eq!(content(album.root.path()), before);
    assert_eq!(content(album.target.path()), there);
    assert!(cancelled.history.next_undo().is_none());

    // Nobody answers: the error tells what lacks.
    let operation = Arc::new(Mutex::new(album.operation(FileOpType::Copy)));
    let (sources, destination) = {
        let operation = operation.lock().unwrap();
        (operation.sources.clone(), operation.destination.clone())
    };
    let error = FileOperationManager::perform_copy(&operation, sources, destination, false, None)
        .unwrap_err();
    let missing = NotEnoughSpace::from_message(&error).expect(&error);
    let target = fs::canonicalize(album.target.path()).unwrap().join("album");
    // The folder is not there yet.
    let mount = crate::platform::platform()
        .volumes()
        .mounted_at(target.parent().unwrap());
    assert!(mount.is_some());
    let told = NotEnoughSpace::new(&target, ALBUM, 20_000).mounted(mount.as_deref());
    assert_eq!(missing, told);
    assert_eq!(content(album.target.path()), there);
}

#[test]
fn a_volume_that_fills_up_waits_for_room_then_goes_on() {
    let here = (FileOpType::Copy, tempfile::tempdir().unwrap());
    #[cfg(unix)]
    let far = elsewhere().map(|target| (FileOpType::Move, target));
    #[cfg(windows)]
    let far = None;
    for (kind, target) in std::iter::once(here).chain(far) {
        let album = Album::new(target);
        let (source, target) = (album.root.path().join("album"), album.target.path());
        fs::write(source.join("large.jpg"), vec![7; 300_000]).unwrap();
        let expected = content(&source);
        // The volume tells more than it takes.
        tell(target, 1 << 30);
        pretended::fill(target, 100_000);
        let mut asked = 0;
        let run = run(album.operation(kind.clone()), |item| {
            asked += 1;
            assert!(item.source.ends_with("large.jpg"));
            // No part of it stays.
            let there = content(&target.join("album"));
            assert!(there.keys().all(|name| expected.contains_key(name)));
            assert!(!there.contains_key(Path::new("large.jpg")));
            if asked == 1 {
                // It tells room for it now.
                assert_eq!(amounts(item), None);
                tell(target, 1000);
            } else {
                // Asked again without writing: it still had no room for this file.
                let (needed, free) = amounts(item).unwrap();
                assert!(needed >= 300_000, "{needed}");
                assert_eq!(free, 1000);
                tell(target, 1 << 30);
                pretended::fill(target, u64::MAX);
            }
            Some(FailureAnswer::Retry)
        });
        assert_eq!(asked, 2);
        assert_eq!(run.operation.status, OpStatus::Completed, "{kind:?}");
        assert_eq!(content(&target.join("album")), expected);
        assert_eq!(source.exists(), kind == FileOpType::Copy);
    }
}

#[test]
fn all_that_a_full_volume_stops_asks_once() {
    let album = Album::here();
    let target = album.target.path();
    tell(target, 1 << 30);
    pretended::fill(target, 1000);
    let operation = album.operation(FileOpType::Copy);
    operation.turbo_flag.store(true, Ordering::Relaxed);
    let run = run(operation, |_| {
        // Long enough for all the workers to wait.
        std::thread::sleep(Duration::from_millis(300));
        pretended::fill(target, u64::MAX);
        Some(FailureAnswer::Retry)
    });
    assert_eq!(run.asked.len(), 1, "{:?}", run.names());
    assert_eq!(run.operation.status, OpStatus::Completed);
    let expected = content(&album.root.path().join("album"));
    assert_eq!(content(&target.join("album")), expected);
}

#[test]
fn skipping_the_failures_does_not_skip_a_full_volume() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    let target = album.target.path();
    fs::write(album.path("large.jpg"), vec![7; 300_000]).unwrap();
    tell(target, 1 << 30);
    pretended::fill(target, 100_000);
    let refused = Refused::file(&album.path("0.jpg"));
    let run = run(album.operation(FileOpType::Copy), |item| {
        if NotEnoughSpace::from_message(&item.cause).is_none() {
            return Some(FailureAnswer::SkipAll);
        }
        pretended::fill(target, u64::MAX);
        Some(FailureAnswer::Retry)
    });
    drop(refused);
    assert!(run.names().contains(&"large.jpg".to_string()));
    assert_eq!(run.left().failed, 1);
    assert!(album.copied("large.jpg").exists());
}

#[test]
fn a_redo_too_large_asks_too() {
    let album = Album::here();
    let target = album.target.path();
    tell(target, ALBUM);
    let done = run(album.operation(FileOpType::Copy), |_| None);
    assert_eq!(done.operation.status, OpStatus::Completed);
    undo(&done);
    tell(target, 20_000);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (queued, shown) = futures::channel::oneshot::channel();
    let manager = Arc::new(FileOperationManager::new());
    let panel = crate::systems::file_ops::RedoCopyPanel {
        manager: manager.clone(),
        runtime: runtime.handle().clone(),
        history: done.history.clone(),
        turbo: false,
        queued: Mutex::new(Some(queued)),
    };
    std::thread::scope(|scope| {
        let redone = scope.spawn(|| {
            let redo = crate::commands::ops::redo_last_action_shown(&done.history, &panel);
            tokio::runtime::Runtime::new().unwrap().block_on(redo)
        });
        let id = runtime.block_on(shown).unwrap();
        let item = loop {
            if let Some(item) = manager.failed_item(&id) {
                break item;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(amounts(&item), Some((ALBUM, 20_000)));
        tell(target, ALBUM);
        assert!(manager.answer_failure(&id, item.question, FailureAnswer::Retry));
        assert!(redone.join().unwrap().is_ok());
    });
    let expected = content(&album.root.path().join("album"));
    assert_eq!(content(&target.join("album")), expected);
}
