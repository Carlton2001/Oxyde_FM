use super::*;
use std::{
    sync::atomic::AtomicUsize,
    time::{Duration, Instant},
};

fn several(root: &Path) -> Disks {
    Disks::with(root, |_| 1 << 42, |_| true)
}

fn one(root: &Path) -> Disks {
    Disks::with(root, |_| 0, |_| false)
}

/// Everything a walk of `root` finds, in its order.
fn found(
    root: &Path,
    recursive: bool,
    disks: &Disks,
    examine: Examine<'_, PathBuf>,
) -> Vec<PathBuf> {
    let running = AtomicBool::new(false);
    with_walk(root, recursive, disks, &running, examine, |walk| {
        let mut found = Vec::new();
        loop {
            match walk.next().unwrap() {
                Step::Item(path) => found.push(path),
                Step::Nothing => {}
                Step::Done => return found,
            }
        }
    })
}

fn everything(met: &Met<'_>) -> Seen<PathBuf> {
    Seen {
        item: Some(met.path()),
        enter: true,
    }
}

/// Folders of every shape: deep, empty, and larger than one reading.
fn tree() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for folder in 0..FOLDER_PART + 5 {
        let folder = root.path().join(format!("{folder:02}"));
        std::fs::create_dir_all(folder.join("a/b/c")).unwrap();
        std::fs::create_dir(folder.join("empty")).unwrap();
        for file in ["1.txt", "a/2.txt", "a/b/3.txt", "a/b/c/4.txt", "z.txt"] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
    }
    let large = root.path().join("05/a/large");
    std::fs::create_dir(&large).unwrap();
    for index in 0..FOLDER_PART * 3 {
        std::fs::write(large.join(format!("{index:03}.txt")), b"").unwrap();
        if index % 7 == 0 {
            std::fs::create_dir(large.join(format!("{index:03}"))).unwrap();
            std::fs::write(large.join(format!("{index:03}/in.txt")), b"").unwrap();
        }
    }
    root
}

#[test]
fn threads_find_everything_in_the_order_of_a_single_one() {
    let root = tree();
    let root = root.path();
    let expected = found(root, true, &one(root), &everything);
    let files = FOLDER_PART * 3;
    assert_eq!(
        expected.len(),
        (FOLDER_PART + 5) * 10 + 1 + files + 2 * files.div_ceil(7)
    );
    for _ in 0..20 {
        assert_eq!(found(root, true, &several(root), &everything), expected);
    }
    // Some things found only, and folders left out with all they hold.
    let some = |met: &Met<'_>| Seen {
        item: met.name().ends_with(".txt").then(|| met.path()),
        enter: met.name() != "b",
    };
    let expected = found(root, true, &one(root), &some);
    assert!(expected.iter().any(|path| path.ends_with("in.txt")));
    assert!(!expected
        .iter()
        .any(|path| path.ends_with("3.txt") && path.ends_with("b/3.txt")));
    assert_eq!(found(root, true, &several(root), &some), expected);
    // The folder alone.
    let expected = found(root, false, &one(root), &everything);
    assert_eq!(expected.len(), FOLDER_PART + 5);
    assert_eq!(found(root, false, &several(root), &everything), expected);
}

#[test]
fn threads_share_the_folders_of_an_internal_disk_only() {
    let root = tree();
    let readers = |disks: &Disks| {
        let readers = Mutex::new(HashMap::new());
        found(root.path(), true, disks, &|met| {
            // Long enough for every thread to come and take a folder.
            thread::sleep(Duration::from_micros(200));
            *readers
                .lock()
                .unwrap()
                .entry(thread::current().id())
                .or_insert(0) += 1;
            everything(met)
        });
        readers.into_inner().unwrap()
    };
    let here = thread::current().id();
    assert_eq!(
        readers(&one(root.path())).into_keys().collect::<Vec<_>>(),
        [here]
    );
    if thread::available_parallelism().is_ok_and(|threads| threads.get() > 1) {
        assert!(readers(&several(root.path())).len() > 1);
    }
}

#[test]
fn threads_pause_when_the_walk_does_not_follow() {
    let root = tempfile::tempdir().unwrap();
    // Far more than what the threads may keep.
    for folder in 0..FOLDER_PART {
        let folder = root.path().join(format!("{folder:02}"));
        std::fs::create_dir(&folder).unwrap();
        for file in 0..FOLDER_PART {
            std::fs::write(folder.join(format!("{file:02}")), b"").unwrap();
        }
    }
    let seen = AtomicUsize::new(0);
    let running = AtomicBool::new(false);
    let disks = several(root.path());
    let examine = |met: &Met<'_>| {
        seen.fetch_add(1, Ordering::Relaxed);
        everything(met)
    };
    // The folder itself, what may be kept, and the reading each thread had begun.
    let most = FOLDER_PART + READ_AHEAD + MAX_READERS * FOLDER_PART;
    let count = with_walk(root.path(), true, &disks, &running, &examine, |walk| {
        assert!(matches!(walk.next().unwrap(), Step::Nothing));
        let (mut last, mut since) = (0, Instant::now());
        while since.elapsed() < Duration::from_millis(200) {
            let now = seen.load(Ordering::Relaxed);
            if now != last {
                (last, since) = (now, Instant::now());
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(last <= most, "{last} entries read ahead, {most} at most");
        let mut count = 0;
        loop {
            match walk.next().unwrap() {
                Step::Item(_) => count += 1,
                Step::Nothing => {}
                Step::Done => return count,
            }
        }
    });
    assert_eq!(count, FOLDER_PART * (FOLDER_PART + 1));
}

#[test]
fn a_walk_left_early_stops_its_threads() {
    let root = tree();
    let running = AtomicBool::new(false);
    let disks = several(root.path());
    with_walk(root.path(), true, &disks, &running, &everything, |walk| {
        while !matches!(walk.next().unwrap(), Step::Item(_)) {}
    });
    // Cancelled from the start, it finds nothing and its threads end too.
    let cancelled = AtomicBool::new(true);
    with_walk(root.path(), true, &disks, &cancelled, &everything, |walk| {
        assert!(!matches!(walk.next().unwrap(), Step::Item(_)));
    });
}

#[test]
#[should_panic(expected = "a broken criterion")]
fn a_panic_in_a_thread_ends_the_walk() {
    let root = tree();
    let here = thread::current().id();
    found(root.path(), true, &several(root.path()), &|met| {
        assert!(thread::current().id() == here, "a broken criterion");
        // Leaves the folders to the threads.
        thread::sleep(Duration::from_millis(1));
        everything(met)
    });
    // One processor: nothing was read by another thread.
    panic!("a broken criterion");
}

#[test]
fn only_a_searched_folder_that_cannot_be_read_fails() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let running = AtomicBool::new(false);
    let absent = root.path().join("absent");
    for disks in [one, several] {
        assert_eq!(
            found(&file, true, &disks(&file), &everything),
            [] as [PathBuf; 0]
        );
        with_walk(
            &absent,
            true,
            &disks(&absent),
            &running,
            &everything,
            |walk| {
                assert!(walk.next().is_err());
            },
        );
    }
}

/// `/dev` holds folders of other devices on every Linux system.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_mounted_under_the_searched_folder_is_read_by_one_thread_unless_it_takes_several() {
    use std::collections::BTreeSet;
    let shared = Path::new("/dev/shm");
    let folder = tempfile::tempdir_in(shared).unwrap();
    for index in 0..FOLDER_PART {
        let inner = folder.path().join(format!("{index:02}/inner"));
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("file"), b"").unwrap();
    }
    let readers = |disks: &Disks| {
        let readers = Mutex::new(BTreeSet::new());
        let found = found(Path::new("/dev"), true, disks, &|met| {
            let path = met.path();
            // Read as a search does, to learn the device of a folder.
            let read = met.metadata().is_ok();
            let ours = path.starts_with(folder.path());
            if ours {
                thread::sleep(Duration::from_micros(200));
                let reader = format!("{:?}", thread::current().id());
                readers.lock().unwrap().insert(reader);
            }
            Seen {
                item: ours.then_some(path.clone()),
                enter: read && (path == shared || ours),
            }
        });
        assert_eq!(found.len(), 1 + 3 * FOLDER_PART);
        readers.into_inner().unwrap()
    };
    let root = Path::new("/dev");
    let here = format!("{:?}", thread::current().id());
    let mounted = Disks::with(root, |_| 1 << 42, |path| !path.starts_with("/dev/shm"));
    assert_eq!(readers(&mounted), BTreeSet::from([here]));
    if thread::available_parallelism().is_ok_and(|threads| threads.get() > 1) {
        assert!(readers(&several(root)).len() > 1);
    }
}
