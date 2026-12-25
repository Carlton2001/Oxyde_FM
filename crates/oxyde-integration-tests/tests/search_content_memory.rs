//! Separate executable: allocator counters must not include other test suites.
use oxyde_search::commands::search::{
    advanced_search, search_as_on_an_internal_ssd_for_tests, AdvancedSearchOptions,
    QuickSearchEvent,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs::File,
    io::{BufRead, BufReader, Write},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::Instant,
};

struct MeasuredAllocator;
static ENABLED: AtomicBool = AtomicBool::new(false);
static LARGEST: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn grow(size: usize) {
    PEAK.fetch_max(
        LIVE.fetch_add(size, Ordering::Relaxed) + size,
        Ordering::Relaxed,
    );
}
fn record(size: usize) {
    if ENABLED.load(Ordering::Relaxed) {
        LARGEST.fetch_max(size, Ordering::Relaxed);
        TOTAL.fetch_add(size, Ordering::Relaxed);
    }
}
unsafe impl GlobalAlloc for MeasuredAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        grow(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        grow(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        grow(size);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        System.realloc(ptr, layout, size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        System.dealloc(ptr, layout)
    }
}
#[global_allocator]
static ALLOCATOR: MeasuredAllocator = MeasuredAllocator;

fn measure<T>(run: impl FnOnce() -> T) -> (T, usize, usize, std::time::Duration) {
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            ENABLED.store(false, Ordering::SeqCst);
        }
    }
    LARGEST.store(0, Ordering::SeqCst);
    TOTAL.store(0, Ordering::SeqCst);
    ENABLED.store(true, Ordering::SeqCst);
    let stop = Stop;
    let started = Instant::now();
    let result = run();
    drop(stop);
    (
        result,
        LARGEST.load(Ordering::SeqCst),
        TOTAL.load(Ordering::SeqCst),
        started.elapsed(),
    )
}

/// The counters are those of the whole process: each test holds this from its start to its
/// end. A test that failed does not stop the next one.
fn exclusive() -> MutexGuard<'static, ()> {
    static RUNNING: Mutex<()> = Mutex::new(());
    let guard = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    search_as_on_an_internal_ssd_for_tests();
    guard
}

#[test]
fn advanced_search_allocations_remain_bounded_as_a_line_grows() {
    let _exclusive = exclusive();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("minified.txt");
    let chunk = [b'x'; 64 * 1024];
    for (megabytes, accents, combining) in [
        (1, false, false),
        (16, false, false),
        (64, false, false),
        (16, true, false),
        (8, true, true),
    ] {
        {
            let mut file = File::create(&path).unwrap();
            let mut marks = [0; 64 * 1024];
            for item in marks.as_chunks_mut::<4>().0 {
                item.copy_from_slice("\u{05b1}\u{05b0}".as_bytes());
            }
            for _ in 0..megabytes * 16 {
                file.write_all(if combining { &marks } else { &chunk })
                    .unwrap();
            }
        }
        if megabytes == 16 && !accents {
            // Calibrate against the old line collector on this exact fixture.
            let (_, maximum, _, elapsed) = measure(|| {
                assert_eq!(
                    BufReader::new(File::open(&path).unwrap())
                        .lines()
                        .next()
                        .unwrap()
                        .unwrap()
                        .len(),
                    megabytes * 1024 * 1024
                );
            });
            println!(
                "old collector: size={megabytes} MiB, largest={maximum} bytes, elapsed={elapsed:?}"
            );
            assert!(maximum >= megabytes * 1024 * 1024);
        }
        let (matches, maximum, total, elapsed) = measure(|| {
            let receiver = advanced_search(
                root.path().to_string_lossy().into_owned(),
                AdvancedSearchOptions {
                    content: "ABSENT_MARKER".into(),
                    ignore_accents: accents,
                    ..Default::default()
                },
                100,
                true,
                true,
                Arc::new(AtomicBool::new(false)),
            );
            let mut matches = 0;
            let mut finished = false;
            for event in receiver {
                match event {
                    QuickSearchEvent::Batch(entries) => matches += entries.len(),
                    QuickSearchEvent::ArchiveSearched { .. } => {}
                    QuickSearchEvent::Finished { .. } => finished = true,
                    QuickSearchEvent::Failed(error) => panic!("{error}"),
                    QuickSearchEvent::ArchiveSkipped { .. }
                    | QuickSearchEvent::ContentSkipped { .. } => {
                        panic!("ordinary text cannot be an archive warning")
                    }
                }
            }
            assert!(finished);
            matches
        });
        println!("streaming search: size={megabytes} MiB, accents={accents}, combining={combining}, largest={maximum} bytes, allocated_total={total} bytes, elapsed={elapsed:?}");
        assert_eq!(matches, 0);
        assert!(maximum < 1024 * 1024, "line-sized allocation: {maximum}");
        assert!(
            total < 4 * 1024 * 1024,
            "allocation grows with input: {total}"
        );
        if combining {
            File::options()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(b"needle")
                .unwrap();
            let receiver = advanced_search(
                root.path().to_string_lossy().into_owned(),
                AdvancedSearchOptions {
                    content: r"\A.*needle\z".into(),
                    content_regex: true,
                    ignore_accents: true,
                    ..Default::default()
                },
                100,
                true,
                true,
                Arc::new(AtomicBool::new(false)),
            );
            let mut paths = Vec::new();
            for event in receiver {
                match event {
                    QuickSearchEvent::Batch(entries) => {
                        paths.extend(entries.into_iter().map(|entry| entry.path))
                    }
                    QuickSearchEvent::Finished { .. } => {}
                    _ => panic!("long normalized file search failed"),
                }
            }
            assert_eq!(paths, vec![path.to_string_lossy().into_owned()]);
        }
    }
}

fn peak_of_a_content_search(root: &std::path::Path, pattern: String) -> usize {
    PEAK.store(LIVE.load(Ordering::SeqCst), Ordering::SeqCst);
    let started = Instant::now();
    let finished = advanced_search(
        root.to_string_lossy().into_owned(),
        AdvancedSearchOptions {
            content: pattern,
            content_regex: true,
            case_sensitive: true,
            ..Default::default()
        },
        100,
        true,
        true,
        Arc::new(AtomicBool::new(false)),
    )
    .into_iter()
    .any(|event| matches!(event, QuickSearchEvent::Finished { .. }));
    let peak = PEAK.load(Ordering::SeqCst);
    println!("peak {} KiB in {:?}", peak / 1024, started.elapsed());
    assert!(finished);
    peak
}

#[test]
fn the_threads_of_a_content_search_share_a_bounded_matching_memory() {
    let _exclusive = exclusive();
    let limit = 48 * 1024 * 1024;

    // Random letters exhaust the cached automata, which leaves the state sets of the engine.
    // Following the groups of this pattern would take some 15 MiB in each thread.
    let root = tempfile::tempdir().unwrap();
    let mut random = 1u32;
    for index in 0..16 {
        let content: Vec<u8> = (0..24 * 1024)
            .map(|_| {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                b"ab"[(random >> 31) as usize]
            })
            .collect();
        std::fs::write(root.path().join(format!("{index}.txt")), content).unwrap();
    }
    let groups = format!("a{}c", "([ab])".repeat(400));
    let groups = peak_of_a_content_search(root.path(), groups);
    assert!(groups < limit, "groups: {} MiB", groups >> 20);

    // A word boundary beside a letter outside ASCII does the same at once, and a line past
    // the line buffer adds the state sets of the streaming search.
    let root = tempfile::tempdir().unwrap();
    let content = format!(
        "{}\n{}\n",
        "a\u{e9} ".repeat(2_000),
        "a\u{e9} ".repeat(20_000)
    );
    for index in 0..48 {
        std::fs::write(root.path().join(format!("{index}.txt")), &content).unwrap();
    }
    let states = peak_of_a_content_search(root.path(), r"\b(?:x|a[ab]{120000}c)".into());
    assert!(states < limit, "states: {} MiB", states >> 20);
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
}
