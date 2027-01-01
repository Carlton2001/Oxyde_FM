use super::{super::disk_turns::with_turn, *};
use std::{
    sync::{mpsc, Condvar, Mutex},
    thread,
    time::Duration,
};

#[derive(Debug, PartialEq)]
struct Found {
    matches: Vec<String>,
    skipped: Vec<String>,
    limited: Option<bool>,
}

fn options(content: &str) -> AdvancedSearchOptions {
    AdvancedSearchOptions {
        content: content.into(),
        recursive: true,
        archives: true,
        ..Default::default()
    }
}

fn params(options: &AdvancedSearchOptions) -> SearchParams {
    let pattern = regex::escape(&options.content);
    SearchParams {
        pattern: options.pattern(&options.query, options.regex).unwrap(),
        min_size: options.min_size,
        max_size: options.max_size,
        min_date: options.min_date,
        max_date: options.max_date,
        content: Some(super::super::content::ContentPattern::new(&pattern, false).unwrap()),
    }
}

/// The disk of an internal solid-state drive, wherever the temporary folder is.
fn internal_disk(root: &Path) -> Disks {
    Disks::with(root, |_| 1 << 41, |_| true)
}

/// Walks with `threads` content threads, or none for 0; `read` replaces the content search
/// of the paths it answers.
fn find(
    root: &Path,
    limit: usize,
    threads: usize,
    cancellation: &Arc<AtomicBool>,
    read: &(dyn Fn(&Path) -> Option<std::io::Result<bool>> + Sync),
) -> Found {
    find_on(
        &internal_disk(root),
        root,
        limit,
        threads,
        cancellation,
        read,
    )
}

fn find_on(
    disks: &Disks,
    root: &Path,
    limit: usize,
    threads: usize,
    cancellation: &Arc<AtomicBool>,
    read: &(dyn Fn(&Path) -> Option<std::io::Result<bool>> + Sync),
) -> Found {
    find_with(root, limit, cancellation, &|search| {
        let finished = AtomicBool::new(false);
        let stop = Stop {
            cancellation,
            finished: &finished,
        };
        let matches = |file: &ContentFile| {
            read(&file.path).unwrap_or_else(|| {
                let pattern = search.params.content.as_ref().unwrap();
                file_contains_content(file, pattern, false, stop, disks)
            })
        };
        if threads == 0 {
            // One thread for everything: the order that the others must keep.
            let alone = Disks::with(root, |_| 0, |_| false);
            search.walk(&alone, &matches, None)
        } else {
            with_content_pool(threads, &finished, &matches, |pool| {
                search.walk(disks, &matches, Some(pool))
            })
        }
    })
}

/// What `run` finds with a search for "needle" under `root`.
fn find_with(
    root: &Path,
    limit: usize,
    cancellation: &Arc<AtomicBool>,
    run: &dyn Fn(&Search) -> Result<(), String>,
) -> Found {
    let options = options("needle");
    let params = params(&options);
    let index = |_: &Path, _: &dyn Fn() -> std::io::Result<()>| Ok(Vec::new());
    let (sender, receiver) = mpsc::sync_channel(8);
    let collector = thread::spawn(move || {
        let mut found = Found {
            matches: Vec::new(),
            skipped: Vec::new(),
            limited: None,
        };
        for event in receiver {
            match event {
                QuickSearchEvent::Batch(batch) => {
                    found
                        .matches
                        .extend(batch.into_iter().map(|file| file.path));
                }
                QuickSearchEvent::ArchiveSkipped { path, .. }
                | QuickSearchEvent::ContentSkipped { path, .. } => found.skipped.push(path),
                QuickSearchEvent::ArchiveSearched { .. } => {}
                QuickSearchEvent::Finished { limited } => found.limited = Some(limited),
                QuickSearchEvent::Failed(error) => panic!("{error}"),
            }
        }
        found
    });
    let search = Search {
        root,
        options: &options,
        params: &params,
        limit,
        show_hidden: false,
        show_system: false,
        cancellation,
        index: &index,
        sender: &sender,
    };
    run(&search).unwrap();
    drop(sender);
    collector.join().unwrap()
}

fn running() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// Every kind of file a content search meets; names say what is expected of them.
fn corpus() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for folder in 0..12 {
        let folder = root.path().join(format!("{folder:02}"));
        std::fs::create_dir_all(folder.join("nested")).unwrap();
        let write =
            |name: &str, content: &[u8]| std::fs::write(folder.join(name), content).unwrap();
        for index in 0..15 {
            write(&format!("{index:02}-no.txt"), b"nothing here\n");
            write(&format!("nested/{index:02}-yes.txt"), b"one\na NEEDLE\n");
        }
        let mut large = b"filler text\n".repeat(60_000);
        write("large-no.log", &large);
        large.extend_from_slice(b"needle");
        write("large-yes.log", &large);
        write(
            "line-yes.min.js",
            &[&vec![b'x'; 200_000][..], b"needle"].concat(),
        );
        write("legacy-yes.txt", b"caf\xe9\nneedle\n");
        let utf16: Vec<u8> = "\u{feff}needle"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        write("utf16-yes.reg", &utf16);
        write("binary-no.bin", b"\0needle");
        write("empty-no.txt", b"");
        write("archive.zip", b"\0not searched");
        write("unreadable-error.txt", b"needle");
        write(".hidden-no.txt", b"needle");
    }
    root
}

fn unreadable(path: &Path) -> Option<std::io::Result<bool>> {
    path.ends_with("unreadable-error.txt")
        .then(|| Err(std::io::Error::other("unreadable")))
}

#[test]
fn threads_find_the_same_files_in_the_same_order_at_every_limit() {
    let root = corpus();
    let every = find(root.path(), 100_000, 0, &running(), &unreadable);
    assert_eq!(every.limited, Some(false));
    assert_eq!(every.matches.len(), 12 * (15 + 4));
    assert!(every.matches.iter().all(|path| path.contains("-yes.")));
    // One archive whose content is not searched and one file in error per folder.
    assert_eq!(every.skipped.len(), 12 * 2);
    for limit in [1, 7, 100, every.matches.len(), 100_000] {
        let expected = find(root.path(), limit, 0, &running(), &unreadable);
        assert_eq!(expected.matches.len(), limit.min(every.matches.len()));
        assert_eq!(expected.limited, Some(limit <= every.matches.len()));
        for threads in [1, 3, MAX_READERS] {
            let found = find(root.path(), limit, threads, &running(), &unreadable);
            assert_eq!(found, expected, "{limit} {threads}");
        }
    }
}

#[test]
fn a_slow_first_file_keeps_its_place_without_stopping_the_others() {
    let root = tempfile::tempdir().unwrap();
    for index in 0..50 {
        std::fs::write(root.path().join(format!("{index:02}.txt")), b"needle").unwrap();
    }
    let expected = find(root.path(), 100, 0, &running(), &|_| None);
    let first = expected.matches[0].clone();
    let others = Mutex::new(0);
    let read = Condvar::new();
    // The first file ends after all the others.
    let slow = |path: &Path| {
        let mut count = others.lock().unwrap();
        if path == Path::new(&first) {
            let (count, wait) = read
                .wait_timeout_while(count, Duration::from_secs(30), |count| *count < 49)
                .unwrap();
            assert!(!wait.timed_out(), "{count} files read");
        } else {
            *count += 1;
            read.notify_all();
        }
        Some(Ok(true))
    };
    assert_eq!(find(root.path(), 100, 2, &running(), &slow), expected);
}

#[test]
fn cancelling_ends_every_thread_without_a_final_event() {
    let root = corpus();
    let cancellation = running();
    let reading = AtomicBool::new(false);
    let blocked = |_: &Path| {
        // Cancelled while every thread reads: nothing else ends these reads.
        reading.store(true, Ordering::SeqCst);
        while !cancellation.load(Ordering::Relaxed) {
            thread::yield_now();
        }
        Some(Ok(true))
    };
    let found = thread::scope(|scope| {
        scope.spawn(|| {
            while !reading.load(Ordering::SeqCst) {
                thread::yield_now();
            }
            cancellation.store(true, Ordering::Relaxed);
        });
        find(root.path(), 100, 4, &cancellation, &blocked)
    });
    assert_eq!(found.limited, None);
    assert_eq!(found.matches, Vec::<String>::new());
}

#[test]
fn a_search_cancelled_while_waiting_for_its_disk_ends() {
    let root = corpus();
    let cancellation = running();
    let ended = AtomicBool::new(false);
    // A disk of its own, so that no other test waits for these turns.
    let disks = Disks::with(root.path(), |_| 1 << 40, |_| true);
    let disk = disks.disk_of_file(&root.path().join("00/00-no.txt"));
    let (found, waited) = thread::scope(|scope| {
        let (held_tx, held_rx) = mpsc::channel();
        // Other searches hold every turn of the disk until the cancelled one has returned.
        // The delay only turns a wait that ignores the cancellation into a failure.
        for _ in 0..MAX_READERS {
            let (held, ended) = (held_tx.clone(), &ended);
            scope.spawn(move || {
                with_turn(disk, false, &|| false, || {
                    held.send(()).unwrap();
                    let started = Instant::now();
                    while !ended.load(Ordering::SeqCst) && started.elapsed().as_secs() < 20 {
                        thread::sleep(Duration::from_millis(1));
                    }
                })
            });
        }
        for _ in 0..MAX_READERS {
            held_rx.recv().unwrap();
        }
        let canceller = scope.spawn(|| {
            thread::sleep(Duration::from_millis(50));
            cancellation.store(true, Ordering::Relaxed);
            Instant::now()
        });
        let found = find_on(&disks, root.path(), 100, 4, &cancellation, &|_| None);
        let returned = Instant::now();
        ended.store(true, Ordering::SeqCst);
        (found, returned - canceller.join().unwrap())
    });
    assert_eq!(found.limited, None);
    assert_eq!(found.matches, Vec::<String>::new());
    assert!(waited < Duration::from_secs(5), "{waited:?}");
}

#[test]
fn concurrent_searches_each_find_everything() {
    let root = corpus();
    let expected = find(root.path(), 100_000, 0, &running(), &unreadable);
    thread::scope(|scope| {
        let searches: Vec<_> = [0, 4, MAX_READERS, MAX_READERS]
            .into_iter()
            .map(|threads| {
                let root = root.path();
                scope.spawn(move || find(root, 100_000, threads, &running(), &unreadable))
            })
            .collect();
        for search in searches {
            assert_eq!(search.join().unwrap(), expected);
        }
    });
}

#[cfg(windows)]
#[test]
fn a_file_locked_by_another_program_does_not_stop_the_search() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(root.path().join(name), b"needle").unwrap();
    }
    let _locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.path().join("b.txt"))
        .unwrap();
    for threads in [0, 4] {
        let found = find(root.path(), 100, threads, &running(), &|_| None);
        assert_eq!(found.matches.len(), 2);
        assert_eq!(found.limited, Some(false));
    }
}

#[test]
fn the_public_search_finds_what_a_sequential_walk_finds() {
    let root = corpus();
    let expected = find(root.path(), 100_000, 0, &running(), &|_| None);
    let events = super::super::advanced_search(
        root.path().to_string_lossy().into_owned(),
        AdvancedSearchOptions {
            archives: false,
            ..options("needle")
        },
        100_000,
        false,
        false,
        running(),
    );
    let mut matches = Vec::new();
    for event in events {
        if let QuickSearchEvent::Batch(batch) = event {
            matches.extend(batch.into_iter().map(|file| file.path));
        }
    }
    assert_eq!(matches, expected.matches);
}

#[test]
fn a_search_on_an_internal_disk_reads_in_several_threads() {
    static READERS: Mutex<Vec<thread::ThreadId>> = Mutex::new(Vec::new());
    fn number(_: &Path) -> u64 {
        READERS.lock().unwrap().push(thread::current().id());
        1 << 41
    }
    let root = corpus();
    symlink_file(
        root.path().join("00/00-no.txt"),
        root.path().join("link.txt"),
    )
    .unwrap();
    let expected = find(root.path(), 100_000, 0, &running(), &|_| None);
    for internal in [true, false] {
        let disks = Disks::with(
            root.path(),
            number,
            if internal { |_| true } else { |_| false },
        );
        let found = find_with(root.path(), 100_000, &running(), &|search| {
            search.run_on(&disks)
        });
        assert_eq!(found, expected);
        // The walking thread asks for the root; the link is asked for by its reader.
        let own = thread::current().id();
        let readers = std::mem::take(&mut *READERS.lock().unwrap());
        let in_threads = readers.iter().any(|reader| *reader != own);
        let processors = thread::available_parallelism().map_or(1, usize::from);
        assert_eq!(in_threads, internal && processors > 1);
    }
}

#[cfg(unix)]
use std::os::unix::fs::symlink as symlink_file;
#[cfg(windows)]
use std::os::windows::fs::symlink_file;

/// Files under `elsewhere` are on disk 2, a hard disk; the others on disk 1.
fn two_disks(path: &Path) -> u64 {
    1 + u64::from(
        path.components()
            .any(|part| part.as_os_str() == "elsewhere"),
    )
}

#[test]
fn a_link_is_read_on_the_disk_of_its_target_and_leaves_its_folder_alone() {
    let root = tempfile::tempdir().unwrap();
    let (folder, elsewhere) = (root.path().join("folder"), root.path().join("elsewhere"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(folder.join("a.txt"), b"needle").unwrap();
    std::fs::write(folder.join("c.txt"), b"needle").unwrap();
    std::fs::write(elsewhere.join("target.txt"), b"needle").unwrap();
    symlink_file(elsewhere.join("target.txt"), folder.join("b.txt")).unwrap();
    symlink_file(elsewhere.join("missing.txt"), folder.join("broken.txt")).unwrap();

    let disks = Disks::with(&folder, two_disks, |path| two_disks(path) == 1);
    let target = super::super::link_target(&folder.join("b.txt"))
        .unwrap()
        .unwrap();
    let (own, linked) = (
        disks.disk_of_file(&folder.join("a.txt")),
        disks.disk_of_target(&target),
    );
    assert_ne!(own, linked);
    assert_eq!(disks.disk_of_file(&folder.join("c.txt")), own);

    // While another search reads the hard disk, only the link waits.
    let cancellation = running();
    let read = Mutex::new(Vec::new());
    let found = with_turn(linked, false, &|| false, || {
        thread::scope(|scope| {
            scope.spawn(|| {
                let options = options("needle");
                let params = params(&options);
                let never = AtomicBool::new(false);
                let stop = Stop {
                    cancellation: &cancellation,
                    finished: &never,
                };
                for (name, link) in [("a.txt", false), ("c.txt", false), ("b.txt", true)] {
                    let file = ContentFile {
                        path: folder.join(name),
                        link,
                        on_root_volume: true,
                    };
                    let pattern = params.content.as_ref().unwrap();
                    if file_contains_content(&file, pattern, false, stop, &disks).unwrap() {
                        read.lock().unwrap().push(name);
                    }
                }
            });
            let started = Instant::now();
            while read.lock().unwrap().len() < 2 && started.elapsed().as_secs() < 30 {
                thread::yield_now();
            }
            // Time for the link to be read, if it did not wait.
            thread::sleep(Duration::from_millis(100));
            let found = read.lock().unwrap().clone();
            cancellation.store(true, Ordering::Relaxed);
            found
        })
    })
    .unwrap();
    assert_eq!(found, ["a.txt", "c.txt"]);

    let found = find_on(&disks, &folder, 100, 4, &running(), &|_| None);
    assert_eq!(found.matches.len(), 3);
    assert_eq!(found.skipped, Vec::<String>::new());
}

#[test]
fn a_searched_folder_reached_through_a_link_is_paced_by_its_real_disk() {
    let root = tempfile::tempdir().unwrap();
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("nested")).unwrap();
    std::fs::write(elsewhere.join("nested/a.txt"), b"needle").unwrap();
    let link = root.path().join("link");
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&elsewhere, &link).unwrap();
    #[cfg(unix)]
    symlink_file(&elsewhere, &link).unwrap();
    let disks = Disks::with(&link, two_disks, |path| two_disks(path) == 1);
    assert!(!disks.reads_several());
    let real = std::fs::canonicalize(elsewhere.join("nested/a.txt")).unwrap();
    assert_eq!(
        disks.disk_of_file(&link.join("nested/a.txt")),
        disks.disk_of_target(&real)
    );
}

#[cfg(windows)]
#[test]
fn a_link_to_a_cloud_placeholder_is_not_opened() {
    const OFFLINE: u32 = 0x1000;
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("folder")).unwrap();
    let target = root.path().join("placeholder.txt");
    std::fs::write(&target, b"needle").unwrap();
    symlink_file(&target, root.path().join("folder/link.txt")).unwrap();
    let folder = root.path().join("folder");
    let search = || find(&folder, 100, 0, &running(), &|_| None).matches.len();
    assert_eq!(search(), 1);
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(&target, OFFLINE)
        .unwrap();
    assert_eq!(search(), 0);
}

/// Each folder is a question to the system, longer than the reading of its files.
#[test]
fn the_disk_of_the_searched_volume_is_asked_for_once() {
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn number(_: &Path) -> u64 {
        ASKED.fetch_add(1, Ordering::Relaxed);
        1 << 42
    }
    let root = tempfile::tempdir().unwrap();
    for folder in 0..50 {
        let folder = root.path().join(folder.to_string());
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), b"needle").unwrap();
    }
    for threads in [0, 4] {
        let disks = Disks::with(root.path(), number, |_| true);
        ASKED.store(0, Ordering::Relaxed);
        let found = find_on(&disks, root.path(), 100, threads, &running(), &|_| None);
        assert_eq!(found.matches.len(), 50);
        assert_eq!(ASKED.load(Ordering::Relaxed), 1);
    }
}
