use super::*;

const SIZES: [usize; 7] = [0, 1, 4095, 4096, 4097, 65_536, 65_537];

fn scanned(path: &Path) -> ScannedFile {
    let metadata = std::fs::symlink_metadata(path).unwrap();
    ScannedFile {
        path: path.to_path_buf(),
        size: metadata.len(),
        modified: metadata.modified().ok(),
        turn: Turn::default(),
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
    [&vec![7; 70_000][..], end].concat()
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

fn published(files: Vec<ScannedFile>) -> Vec<Vec<String>> {
    let options = DuplicateSearchOptions {
        by_content: true,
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
    for size in SIZES {
        let paths = ["a", "b", "c"].map(|name| root.path().join(name));
        for path in &paths {
            std::fs::write(path, vec![7; size]).unwrap();
            set_modified(path, old);
        }
        let files = || paths.iter().map(|path| scanned(path)).collect::<Vec<_>>();
        assert_eq!(published(files()), [["a", "b", "c"]]);
        // Same size, another date; then another size with its date restored.
        let before = files();
        std::fs::write(&paths[1], vec![8; size]).unwrap();
        set_modified(&paths[1], SystemTime::now());
        assert_eq!(published(before), [["a", "c"]], "{size}");
        let before = files();
        std::fs::write(&paths[0], vec![7; size + 1]).unwrap();
        set_modified(&paths[0], old);
        assert_eq!(published(before), [["b", "c"]], "{size}");
        // One file left is no duplicate.
        let before = files();
        std::fs::remove_file(&paths[0]).unwrap();
        std::fs::write(&paths[1], vec![9; size + 1]).unwrap();
        assert!(published(before).is_empty(), "{size}");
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
    assert_eq!(published(files()).len(), 1);
    let before = files();
    std::fs::write(&paths[0], b"longer").unwrap();
    assert!(published(before).is_empty());
}

/// The files under `root`, in one group, as the folders list them.
fn listed(root: &Path) -> Vec<ListedFile> {
    let scope = Scope {
        shown: EVERYTHING,
        managed: None,
    };
    let running = AtomicBool::new(false);
    let mut files = list_files(
        root,
        &Disks::new(root),
        &Turns::new(),
        scope,
        &running,
        &|| {},
    );
    files.sort_by_key(ListedFile::path);
    files
}

/// Without contents to compare, the list is what the walk that has just ended saw: the files
/// of a group are read when it opens, and before any deletion.
#[test]
fn searches_without_content_show_the_files_as_they_were_listed() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, b"same").unwrap();
    }
    let files = listed(root.path());
    std::fs::write(&paths[0], b"longer").unwrap();
    std::fs::remove_file(&paths[1]).unwrap();
    for (by_name, by_size) in [(true, false), (false, true)] {
        let options = DuplicateSearchOptions {
            by_name,
            by_size,
            ..Default::default()
        };
        let groups = vec![(4, files.iter().collect())];
        let groups = publish(groups, &options, &AtomicBool::new(false));
        let sizes: Vec<_> = groups[0].files.iter().map(|file| file.size).collect();
        assert_eq!((groups.len(), groups[0].size), (1, 4));
        assert_eq!(sizes, [4, 4]);
        let found: Vec<_> = groups[0].files.iter().filter_map(FoundFile::of).collect();
        assert!(!is_unchanged(&found, by_size));
    }
}

/// What the content comparison starts from, for files listed before `change`.
fn asked(root: &Path, by_name: bool, change: impl FnOnce()) -> (Vec<Vec<String>>, usize) {
    let options = DuplicateSearchOptions {
        by_name,
        by_content: true,
        ..Default::default()
    };
    let files = listed(root);
    change();
    let groups = by_key(&files, |file| options.key(file.name(), file.size()));
    let state = DuplicateSearchState::new();
    let mut groups: Vec<Vec<String>> = ask_files(groups, &options, &state.1, &state.0)
        .into_iter()
        .map(|(size, files)| {
            let mut names = Vec::new();
            for file in files {
                let metadata = std::fs::symlink_metadata(&file.path).unwrap();
                assert!(file.is_unchanged(&metadata));
                assert_eq!((file.size, file.modified), (size, metadata.modified().ok()));
                names.push(file.path.file_name().unwrap().to_string_lossy().into());
            }
            names.sort();
            names
        })
        .collect();
    groups.sort();
    let unreadable = state.1.lock().unwrap().unreadable;
    (groups, unreadable)
}

#[test]
fn files_are_compared_by_their_own_size_and_date_not_by_those_listed() {
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str, content: &[u8]| {
        let path = root.path().join(name);
        std::fs::write(&path, content).unwrap();
        set_modified(
            &path,
            SystemTime::now() + std::time::Duration::from_secs(60),
        );
    };
    for name in ["a", "b", "c", "d"] {
        write(name, b"four");
    }
    for name in ["e", "f"] {
        write(name, b"seven 7");
    }
    // `a` keeps its size with another date, `c` takes the size of `e`, `d` that of no one.
    let (groups, unreadable) = asked(root.path(), false, || {
        write("a", b"4444");
        write("c", b"7 seven");
        write("d", b"nothing like it");
    });
    assert_eq!(groups, [vec!["a", "b"], vec!["c", "e", "f"]]);
    assert_eq!(unreadable, 0);
}

#[test]
fn a_file_listed_alone_meets_those_that_turn_out_to_have_its_size() {
    let root = tempfile::tempdir().unwrap();
    for (name, content) in [
        ("empty", &b""[..]),
        ("open", b""),
        ("copy", b"seven 7"),
        ("late", b"nine nine"),
        ("other", b"five5"),
    ] {
        std::fs::write(root.path().join(name), content).unwrap();
    }
    // `open` takes the size of `copy`, which took that of `late`, itself of another size.
    let (groups, unreadable) = asked(root.path(), false, || {
        std::fs::write(root.path().join("open"), b"7 seven").unwrap();
        std::fs::write(root.path().join("copy"), b"9999 9999").unwrap();
    });
    assert_eq!(groups, [["copy", "late"]]);
    assert_eq!(unreadable, 0);
    std::fs::write(root.path().join("open"), b"").unwrap();
    let (groups, _) = asked(root.path(), false, || {
        std::fs::write(root.path().join("open"), b"5five").unwrap();
    });
    assert_eq!(groups, [["copy", "late"], ["open", "other"]]);
}

#[test]
fn a_file_of_another_size_than_listed_still_needs_the_same_name() {
    let root = tempfile::tempdir().unwrap();
    for folder in ["1", "2", "3"] {
        std::fs::create_dir(root.path().join(folder)).unwrap();
        for name in ["Same", "other"] {
            std::fs::write(root.path().join(folder).join(name), name).unwrap();
        }
    }
    let (groups, _) = asked(root.path(), true, || {
        std::fs::write(root.path().join("1/Same"), b"other").unwrap();
        std::fs::write(root.path().join("2/other"), b"longer").unwrap();
        std::fs::write(root.path().join("3/other"), b"longer").unwrap();
    });
    assert_eq!(groups, [["Same", "Same"], ["other", "other"]]);
}

#[test]
fn a_file_gone_since_it_was_listed_counts_once_as_unreadable() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["a", "b", "c", "d"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, b"same").unwrap();
    }
    let (groups, unreadable) = asked(root.path(), false, || {
        std::fs::remove_file(&paths[0]).unwrap();
        // No file any more, which is no failure.
        std::fs::remove_file(&paths[1]).unwrap();
        std::fs::create_dir(&paths[1]).unwrap();
    });
    assert_eq!(groups, [["c", "d"]]);
    assert_eq!(unreadable, 1);
}

/// Marks a file as one whose content is in the cloud only.
#[cfg(windows)]
pub(super) fn leave_online(path: &Path) {
    const OFFLINE: u32 = 0x1000;
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(path, OFFLINE)
        .unwrap();
}

#[cfg(windows)]
#[test]
fn files_online_only_are_counted_and_never_read() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "online 1", "online 2"] {
        std::fs::write(root.path().join(name), b"same").unwrap();
    }
    // Alone in its size, it is no candidate.
    std::fs::write(root.path().join("online 3"), b"another size").unwrap();
    for name in ["online 1", "online 2", "online 3"] {
        leave_online(&root.path().join(name));
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let find = |by_content: bool| {
        let state = DuplicateSearchState::new();
        let options = DuplicateSearchOptions {
            by_size: true,
            by_content,
            ..Default::default()
        };
        let paths = vec![root.path().to_string_lossy().into_owned()];
        let groups = runtime
            .block_on(find_duplicates(&state, paths, options, EVERYTHING))
            .unwrap();
        let names: Vec<Vec<String>> = groups
            .into_iter()
            .map(|group| group.files.into_iter().map(|file| file.name).collect())
            .collect();
        let progress = state.1.lock().unwrap().clone();
        (names, progress.online_only, progress.unreadable)
    };
    assert_eq!(find(true), (vec![vec!["a".into(), "b".into()]], 2, 0));
    // Nothing is read without contents to compare: they are listed.
    let all = ["a", "b", "online 1", "online 2"].map(String::from);
    assert_eq!(find(false), (vec![all.to_vec()], 0, 0));
}

#[cfg(windows)]
#[test]
fn a_file_put_online_since_it_was_listed_is_left_out() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        std::fs::write(root.path().join(name), b"same").unwrap();
    }
    let (groups, unreadable) = asked(root.path(), false, || leave_online(&root.path().join("b")));
    assert_eq!(groups, [["a", "c"]]);
    assert_eq!(unreadable, 0);
}

/// NTFS lists the size a file had under the names it was not written through.
#[test]
fn a_file_written_through_another_hard_link_is_compared_as_it_is() {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    let listed = |name: &str| {
        let mut items = std::fs::read_dir(root.path()).unwrap().map(Result::unwrap);
        let item = items.find(|item| item.file_name() == name).unwrap();
        item.metadata().unwrap().len()
    };
    std::fs::write(path("name"), b"old").unwrap();
    std::fs::hard_link(path("name"), path("link")).unwrap();
    std::fs::write(path("name"), b"new content").unwrap();
    // Another program, an antivirus for one, that closed `link` while `name` was empty leaves it
    // listed with that size, which no other file has: closing it again lists its own.
    if listed("link") == 0 {
        drop(std::fs::File::open(path("link")).unwrap());
    }
    // Alike by the size listed for `link`, then copies of what it really holds.
    std::fs::write(path("decoy"), b"old").unwrap();
    std::fs::write(path("copy"), b"new content").unwrap();
    std::fs::write(path("copy 2"), b"new content").unwrap();
    let groups = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(find_duplicates(
            &DuplicateSearchState::new(),
            vec![root.path().to_string_lossy().into_owned()],
            DuplicateSearchOptions {
                by_content: true,
                ..Default::default()
            },
            EVERYTHING,
        ))
        .unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].size, 11);
    let names: Vec<_> = groups[0].files.iter().map(|file| &file.name).collect();
    assert_eq!(names, ["copy", "copy 2", "link", "name"]);
}

#[test]
fn a_search_cancelled_while_it_compares_finds_nothing() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        std::fs::write(root.path().join(name), b"same").unwrap();
    }
    let files = listed(root.path());
    let options = DuplicateSearchOptions {
        by_content: true,
        ..Default::default()
    };
    let state = DuplicateSearchState::new();
    cancel_find_duplicates(&state);
    let groups = || by_key(&files, |file| options.key(file.name(), file.size()));
    assert!(ask_files(groups(), &options, &state.1, &state.0).is_empty());
    assert!(publish(alike(groups()), &options, &state.0).is_empty());
    assert_eq!(state.1.lock().unwrap().unreadable, 0);
}

#[test]
fn a_vanished_file_counts_once_as_unreadable_and_progress_stays_consistent() {
    let root = tempfile::tempdir().unwrap();
    for size in [0, 4097, 65_536, 65_537] {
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
        assert_eq!(progress.total, if size > 65_536 { 40 } else { 41 });
    }
}

#[test]
fn small_and_larger_files_share_the_last_pass() {
    let root = tempfile::tempdir().unwrap();
    let mut candidates = Vec::new();
    for size in [10usize, 70_000] {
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
