use super::*;

const SIZES: [usize; 5] = [0, 1, 4095, 4096, 4097];

fn scanned(path: &Path) -> ScannedFile {
    let metadata = std::fs::symlink_metadata(path).unwrap();
    ScannedFile {
        path: path.to_path_buf(),
        size: metadata.len(),
        modified: metadata.modified().ok(),
    }
}

/// Runs the content passes on files already scanned; returns the groups and the final progress.
fn identical(candidates: Vec<(u64, Vec<ScannedFile>)>) -> (Vec<Vec<PathBuf>>, DuplicatesProgress) {
    let state = DuplicateSearchState::new();
    let mut groups: Vec<_> = identical_files(candidates, false, &state.1, &state.0)
        .into_iter()
        .map(|(_, files)| {
            let mut paths: Vec<_> = files.into_iter().map(|file| file.path).collect();
            paths.sort();
            paths
        })
        .collect();
    groups.sort();
    let progress = state.1.lock().unwrap().clone();
    (groups, progress)
}

fn set_modified(path: &Path, modified: SystemTime) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(modified).unwrap();
}

#[test]
fn groups_around_the_partial_hash_size_match_a_byte_comparison() {
    let root = tempfile::tempdir().unwrap();
    let mut contents: HashMap<Vec<u8>, Vec<PathBuf>> = HashMap::new();
    for size in SIZES {
        for (name, changed) in [
            ("a", None),
            ("b", None),
            ("first", Some(0)),
            ("last", size.checked_sub(1)),
            ("last-twin", size.checked_sub(1)),
        ] {
            let mut content = vec![7; size];
            if let Some(byte) = changed.and_then(|index| content.get_mut(index)) {
                *byte = if name == "first" { 8 } else { 9 };
            }
            let path = root.path().join(format!("{size}-{name}"));
            std::fs::write(&path, &content).unwrap();
            contents.entry(content).or_default().push(path);
        }
    }
    let mut expected: Vec<Vec<PathBuf>> = contents
        .into_values()
        .filter(|paths| paths.len() > 1)
        .collect();
    expected.iter_mut().for_each(|paths| paths.sort());
    expected.sort();

    let state = DuplicateSearchState::new();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let groups = runtime
        .block_on(find_duplicates(
            &state,
            vec![root.path().to_string_lossy().into_owned()],
            DuplicateSearchOptions {
                by_name: false,
                by_size: true,
                by_content: true,
                ..Default::default()
            },
            EVERYTHING,
        ))
        .unwrap();
    let sizes: Vec<u64> = groups.iter().map(|group| group.size).collect();
    assert!(sizes.is_sorted_by(|a, b| a >= b), "{sizes:?}");
    // The scan answers with canonical paths: names are unique, compare those.
    let names = |paths: Vec<PathBuf>| -> Vec<String> {
        paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    let mut found: Vec<Vec<String>> = groups
        .into_iter()
        .map(|group| names(group.files.iter().map(|f| PathBuf::from(&f.path)).collect()))
        .collect();
    found.sort();
    let mut expected: Vec<Vec<String>> = expected.into_iter().map(names).collect();
    expected.sort();
    assert_eq!(found, expected);
    assert_eq!(state.1.lock().unwrap().unreadable, 0);
}

#[test]
fn a_file_changed_after_the_scan_leaves_its_group() {
    let root = tempfile::tempdir().unwrap();
    for size in SIZES.into_iter().filter(|&size| size > 0) {
        let paths: Vec<PathBuf> = ["a", "b", "c"]
            .iter()
            .map(|name| root.path().join(format!("{size}-{name}")))
            .collect();
        for path in &paths {
            std::fs::write(path, vec![7; size]).unwrap();
        }
        let candidates = vec![(
            size as u64,
            paths.iter().map(|path| scanned(path)).collect(),
        )];
        let mut content = vec![7; size];
        content[size - 1] = 8;
        std::fs::write(&paths[1], content).unwrap();
        let (groups, progress) = identical(candidates);
        assert_eq!(groups, [[paths[0].clone(), paths[2].clone()]], "{size}");
        assert_eq!(progress.unreadable, 0);
    }
}

/// Longer than the partial hashes: `end` is the only difference.
fn large(end: &[u8]) -> Vec<u8> {
    [&vec![7; 9000][..], end].concat()
}

#[test]
fn a_file_that_only_became_identical_after_the_scan_is_left_out() {
    let root = tempfile::tempdir().unwrap();
    let old = SystemTime::now() - std::time::Duration::from_secs(60);
    let (a, b) = (root.path().join("a"), root.path().join("b"));
    // Same size, then another size: both hash like `a` once read.
    for (content, before) in [
        (b"final".to_vec(), b"other".to_vec()),
        (b"final".to_vec(), b"longer before".to_vec()),
        (large(b"final"), large(b"other")),
        (large(b"final"), large(b"longer before")),
    ] {
        std::fs::write(&a, &content).unwrap();
        std::fs::write(&b, &before).unwrap();
        set_modified(&b, old);
        let changed = scanned(&b);
        std::fs::write(&b, &content).unwrap();
        let cancel = AtomicBool::new(false);
        assert!(hash_whole_file(&changed, &cancel).unwrap().is_none());
        let (groups, _) = identical(vec![(changed.size, vec![scanned(&a), changed])]);
        assert!(groups.is_empty());
    }
}

#[test]
fn a_file_that_grew_is_left_out_even_with_its_date_restored() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a");
    for size in [4096, 4097] {
        std::fs::write(&path, vec![7; size]).unwrap();
        let before = scanned(&path);
        std::fs::write(&path, vec![7; size + 1]).unwrap();
        set_modified(&path, before.modified.unwrap());
        let cancel = AtomicBool::new(false);
        assert!(hash_whole_file(&before, &cancel).unwrap().is_none());
    }
}

fn published(files: Vec<ScannedFile>, criteria: (bool, bool, bool)) -> Vec<Vec<String>> {
    let options = DuplicateSearchOptions {
        by_name: criteria.0,
        by_size: criteria.1,
        by_content: criteria.2,
        ..Default::default()
    };
    publish(
        vec![(files[0].size, files)],
        &options,
        &AtomicBool::new(false),
    )
    .into_iter()
    .map(|group| group.files.into_iter().map(|file| file.name).collect())
    .collect()
}

#[test]
fn a_file_changed_after_its_last_read_is_not_published() {
    let root = tempfile::tempdir().unwrap();
    let old = SystemTime::now() - std::time::Duration::from_secs(60);
    let content = (false, false, true);
    for size in SIZES {
        let paths = ["a", "b", "c"].map(|name| root.path().join(name));
        for path in &paths {
            std::fs::write(path, vec![7; size]).unwrap();
            set_modified(path, old);
        }
        let files = || paths.iter().map(|path| scanned(path)).collect::<Vec<_>>();
        assert_eq!(published(files(), content), [["a", "b", "c"]]);
        // Same size, another date; then another size with its date restored.
        let before = files();
        std::fs::write(&paths[1], vec![8; size]).unwrap();
        set_modified(&paths[1], SystemTime::now());
        assert_eq!(published(before, content), [["a", "c"]], "{size}");
        let before = files();
        std::fs::write(&paths[0], vec![7; size + 1]).unwrap();
        set_modified(&paths[0], old);
        assert_eq!(published(before, content), [["b", "c"]], "{size}");
        // One file left is no duplicate.
        let before = files();
        std::fs::remove_file(&paths[0]).unwrap();
        std::fs::write(&paths[1], vec![9; size + 1]).unwrap();
        assert!(published(before, content).is_empty(), "{size}");
    }
}

#[test]
fn files_without_a_date_are_compared_by_their_size() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, b"same").unwrap();
    }
    let files = || {
        paths
            .iter()
            .map(|path| ScannedFile {
                modified: None,
                ..scanned(path)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(identical(vec![(4, files())]).0.len(), 1);
    assert_eq!(published(files(), (false, false, true)).len(), 1);
    let before = files();
    std::fs::write(&paths[0], b"longer").unwrap();
    assert!(published(before, (false, false, true)).is_empty());
}

#[test]
fn searches_without_content_check_only_what_they_compare() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, b"same").unwrap();
    }
    let files = || paths.iter().map(|path| scanned(path)).collect::<Vec<_>>();
    let before = files();
    set_modified(
        &paths[0],
        SystemTime::now() + std::time::Duration::from_secs(60),
    );
    assert_eq!(published(before, (false, true, false)).len(), 1);
    let (named, sized) = (files(), files());
    std::fs::write(&paths[0], b"longer").unwrap();
    assert_eq!(published(named, (true, false, false)).len(), 1);
    assert!(published(sized, (false, true, false)).is_empty());
}

#[test]
fn a_vanished_file_counts_once_as_unreadable_and_progress_stays_consistent() {
    let root = tempfile::tempdir().unwrap();
    for size in [0, 4096, 4097] {
        let paths: Vec<PathBuf> = (0..41)
            .map(|index| root.path().join(format!("{size}-{index:02}")))
            .collect();
        for path in &paths {
            std::fs::write(path, vec![7; size]).unwrap();
        }
        let candidates = vec![(
            size as u64,
            paths.iter().map(|path| scanned(path)).collect(),
        )];
        std::fs::remove_file(&paths[20]).unwrap();
        let (groups, progress) = identical(candidates);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 40);
        assert_eq!(progress.unreadable, 1, "{size}");
        assert_eq!(progress.stage, DuplicateStage::Hashing);
        assert!(progress.current <= progress.total);
        // The larger files lose the missing one in their first pass.
        assert_eq!(progress.total, if size > 4096 { 40 } else { 41 });
    }
}

#[test]
fn small_and_larger_files_share_the_last_pass() {
    let root = tempfile::tempdir().unwrap();
    let mut candidates = Vec::new();
    for size in [10usize, 5000] {
        let paths: Vec<PathBuf> = (0..20)
            .map(|index| root.path().join(format!("{size}-{index:02}")))
            .collect();
        for path in &paths {
            std::fs::write(path, vec![7; size]).unwrap();
        }
        candidates.push((
            size as u64,
            paths.iter().map(|path| scanned(path)).collect(),
        ));
    }
    let (groups, progress) = identical(candidates);
    assert_eq!(groups.iter().map(Vec::len).collect::<Vec<_>>(), [20, 20]);
    // Reports from several threads may arrive out of order.
    assert_eq!(progress.total, 40);
    assert!(progress.current <= 40);
}

#[test]
fn the_names_of_one_file_are_left_out_on_demand_but_not_beside_a_copy() {
    let root = tempfile::tempdir().unwrap();
    let [a, link, copy] = ["a", "link", "copy"].map(|name| root.path().join(name));
    std::fs::write(&a, b"content").unwrap();
    std::fs::hard_link(&a, &link).unwrap();
    let groups = |paths: &[&PathBuf], skip_hard_links| {
        let options = DuplicateSearchOptions {
            by_size: true,
            skip_hard_links,
            ..Default::default()
        };
        let files = paths.iter().map(|path| scanned(path)).collect();
        publish(vec![(7, files)], &options, &AtomicBool::new(false)).len()
    };
    assert_eq!(groups(&[&a, &link], false), 1);
    assert_eq!(groups(&[&a, &link], true), 0);
    std::fs::write(&copy, b"content").unwrap();
    assert_eq!(groups(&[&a, &link, &copy], true), 1);
}
