use super::*;
use std::sync::atomic::AtomicUsize;

fn measure(
    path: &Path,
    pool: Arc<rayon::ThreadPool>,
    requested: Arc<AtomicBool>,
    checkpoint: impl Fn() + Sync,
) -> Result<FolderSizeResult, CommandError> {
    measure_within(path, None, pool, requested, checkpoint).map(|result| result.unwrap())
}

fn measure_within(
    path: &Path,
    limit: Option<Duration>,
    pool: Arc<rayon::ThreadPool>,
    requested: Arc<AtomicBool>,
    checkpoint: impl Fn() + Sync,
) -> Result<Option<FolderSizeResult>, CommandError> {
    scan(
        path,
        limit,
        ScanCancellation {
            requested,
            abandoned: Arc::new(AtomicBool::new(false)),
        },
        pool,
        Arc::new(AtomicBool::new(true)),
        checkpoint,
    )
}

/// Files, folders and size of `path`, read by three workers.
fn totals(path: &Path) -> (u64, u64, u64) {
    let pool = make_pool(3).unwrap();
    let result = measure(path, pool, Arc::new(AtomicBool::new(false)), || {}).unwrap();
    (result.files_count, result.folders_count, result.size)
}

fn write(path: PathBuf, length: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![0; length]).unwrap();
}

#[cfg(target_os = "windows")]
fn link(link: &Path, target: &Path) {
    crate::platform::windows_reparse_tests::junction(link, target);
}

#[cfg(not(target_os = "windows"))]
fn link(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[test]
fn a_nested_tree_counts_every_file_and_folder_once_but_not_its_root() {
    let root = tempfile::tempdir().unwrap();
    let (mut files, mut folders, mut size) = (1, 1, 7);
    write(root.path().join(".own"), 7);
    std::fs::create_dir(root.path().join("empty")).unwrap();
    for branch in 0..5 {
        let mut folder = root.path().join(branch.to_string());
        for depth in 0..6 {
            folder.push(format!("level {depth}"));
            for file in 0..=depth {
                write(folder.join(file.to_string()), branch * 10 + file);
                files += 1;
                size += (branch * 10 + file) as u64;
            }
        }
        folders += 7;
    }
    assert_eq!(totals(root.path()), (files, folders, size));
}

#[test]
fn an_excluded_place_is_neither_counted_nor_entered_wherever_the_walk_starts() {
    let root = tempfile::tempdir().unwrap();
    let branch = root.path().join("Microsoft/Windows");
    write(branch.join("Containers/layers/big"), 1000);
    write(branch.join("Containers backup/kept"), 1);
    write(root.path().join("Containers/kept"), 10);
    write(root.path().join("SYSTEM Volume Information/big"), 1000);
    assert_eq!(totals(root.path()), (2, 4, 11));
    // The start may already lie in the branch: at its door, then inside.
    assert_eq!(totals(&branch), (1, 1, 1));
    assert_eq!(totals(&branch.join("Containers")), (0, 0, 0));
    assert_eq!(totals(&branch.join("Containers/layers")), (0, 0, 0));
}

#[test]
fn the_name_alone_never_clears_a_folder_that_its_whole_path_excludes() {
    let names = [
        "Microsoft",
        "windows",
        "CONTAINERS",
        "containers2",
        "System Volume Information",
        "système",
        r"windows\Containers",
        r"x\system volume information",
    ];
    let mut parents = vec![PathBuf::from("root")];
    for _ in 0..3 {
        parents = parents
            .iter()
            .flat_map(|parent| {
                std::iter::once(parent.clone()).chain(names.iter().map(|name| parent.join(name)))
            })
            .filter(|parent| !excluded(parent))
            .collect();
    }
    let mut reached = 0;
    for parent in &parents {
        for name in names {
            if excluded(&parent.join(name)) {
                assert!(may_exclude(OsStr::new(name)), "{parent:?} {name}");
                reached += 1;
            }
        }
    }
    assert!(reached > 0);
}

#[test]
fn a_flat_folder_stops_at_the_entry_where_it_is_cancelled() {
    let root = tempfile::tempdir().unwrap();
    for index in 0..200 {
        std::fs::write(root.path().join(index.to_string()), b"size").unwrap();
    }
    let requested = Arc::new(AtomicBool::new(false));
    let read = AtomicUsize::new(0);
    let result = measure(
        root.path(),
        make_pool(1).unwrap(),
        requested.clone(),
        || {
            if read.fetch_add(1, Ordering::Relaxed) == 9 {
                requested.store(true, Ordering::Relaxed);
            }
        },
    );
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    assert_eq!(read.into_inner(), 10);
}

#[test]
fn a_walk_that_outlasts_its_limit_tells_no_partial_total() {
    let root = tempfile::tempdir().unwrap();
    for index in 0..40 {
        write(root.path().join(format!("{index}/file")), index);
    }
    let within = |limit, checkpoint: &(dyn Fn() + Sync)| {
        measure_within(
            root.path(),
            Some(limit),
            make_pool(2).unwrap(),
            Arc::new(AtomicBool::new(false)),
            checkpoint,
        )
        .unwrap()
        .map(|result| (result.files_count, result.folders_count, result.size))
    };
    assert_eq!(within(Duration::ZERO, &|| {}), None);
    let slow = || std::thread::sleep(Duration::from_millis(5));
    assert_eq!(within(Duration::from_millis(20), &slow), None);
    let enough = within(Duration::from_secs(3600), &|| {});
    assert_eq!(enough, Some((40, 40, 780)));
    assert_eq!(enough, Some(totals(root.path())));
}

#[test]
fn links_and_junctions_are_neither_counted_nor_entered() {
    let fixture = tempfile::tempdir().unwrap();
    let (root, target) = (fixture.path().join("root"), fixture.path().join("target"));
    write(root.join("sub/own"), 3);
    write(target.join("deep/elsewhere"), 1000);
    link(&root.join("beside"), &target);
    // A loop must not be followed either.
    link(&root.join("sub/loop"), &root);
    assert_eq!(totals(&root), (1, 1, 3));
    assert_eq!(totals(&root.join("beside")), (0, 0, 0));
}

#[test]
fn a_deep_tree_costs_no_stack() {
    let root = tempfile::tempdir().unwrap();
    let mut folder = root.path().to_path_buf();
    for _ in 0..500 {
        folder.push("d");
        std::fs::create_dir(&folder).unwrap();
    }
    std::fs::write(folder.join("file"), b"deep").unwrap();
    // Too small for 500 nested listings: each holds over 600 bytes on Windows.
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .stack_size(128 * 1024)
        .build()
        .map(Arc::new)
        .unwrap();
    let result = measure(root.path(), pool, Arc::new(AtomicBool::new(false)), || {}).unwrap();
    assert_eq!((result.files_count, result.folders_count), (1, 500));
}
