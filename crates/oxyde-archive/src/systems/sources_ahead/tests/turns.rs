use super::*;
use crate::systems::compression_sources::plan;
use std::fs;

/// A folder (entry 0) and the files `f00` and up, the fourth one too large to be opened ahead.
fn entries(root: &Path, files: usize) -> Vec<Entry> {
    let folder = root.join("folder");
    fs::create_dir(&folder).unwrap();
    for index in 0..files {
        let size = if index == 3 { LARGEST + 1 } else { 10 };
        fs::write(
            folder.join(format!("f{index:02}")),
            vec![b'x'; size as usize],
        )
        .unwrap();
    }
    plan(&[folder], &mut || Ok(())).unwrap()
}

fn ahead_of(entries: &[Entry]) -> Ahead<'_> {
    Ahead {
        entries,
        held: Default::default(),
        watch: platform().share_broker_io(),
        room: HandleRoom::counted(),
        progress: Mutex::default(),
        moved: Condvar::new(),
    }
}

/// The entries a helper would open now.
fn taken(ahead: &Ahead<'_>) -> Vec<usize> {
    let mut progress = ahead.progress();
    std::iter::from_fn(|| ahead.take(&mut progress).map(|(id, _)| id)).collect()
}

fn slow() {
    std::thread::sleep(SLOW);
}

#[test]
fn small_files_are_opened_ahead_within_the_window_while_openings_are_slow() {
    let temp = tempfile::tempdir().unwrap();
    let entries = entries(temp.path(), 30);
    let ahead = ahead_of(&entries);
    assert_eq!(taken(&ahead), [0; 0], "nothing tells that it is worth it");
    ahead.turn(1, slow);
    let window: Vec<_> = (2..2 + WINDOW).filter(|id| *id != 4).collect();
    assert_eq!(taken(&ahead), window);
    assert_eq!(taken(&ahead), [0; 0], "each only once");
    ahead.turn(2, || ());
    assert_eq!(taken(&ahead), [2 + WINDOW]);
    for flag in &ahead.held {
        flag.store(true, Ordering::Relaxed);
        ahead.turn(3, || ());
        assert_eq!(taken(&ahead), [0; 0], "paused, or cancelled");
        flag.store(false, Ordering::Relaxed);
    }
    // What the operation reached by itself is not opened again.
    ahead.turn(25, || ());
    assert_eq!(taken(&ahead), (26..entries.len()).collect::<Vec<_>>());
}

#[test]
fn files_opened_ahead_are_closed_before_the_operation_goes_on() {
    let temp = tempfile::tempdir().unwrap();
    let entries = entries(temp.path(), 30);
    let ahead = ahead_of(&entries);
    alongside(Some(&ahead), || ahead.turn(0, slow));
    assert!(ahead.progress().ended);
    // Held open, a file could not leave.
    for entry in entries.iter().filter(|entry| !entry.source.is_dir()) {
        fs::remove_file(entry.source.path()).unwrap();
    }
    // A source that is gone is no matter here, nor is an operation that fails at once.
    let gone = ahead_of(&entries);
    gone.turn(0, slow);
    assert_eq!(alongside(Some(&gone), || 7), 7);
    assert_eq!(alongside(None, || 7), 7);
}

#[test]
fn a_panic_of_the_operation_ends_the_helpers() {
    let temp = tempfile::tempdir().unwrap();
    let entries = entries(temp.path(), 5);
    let ahead = ahead_of(&entries);
    let work = std::panic::AssertUnwindSafe(|| {
        alongside(Some(&ahead), || std::panic::resume_unwind(Box::new(())))
    });
    assert!(std::panic::catch_unwind(work).is_err());
}
