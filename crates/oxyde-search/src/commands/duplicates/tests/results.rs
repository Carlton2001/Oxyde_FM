use super::*;
use DuplicateContent::{Different, Identical};

struct Files {
    root: tempfile::TempDir,
    found: Vec<FoundFile>,
}

/// Files of one group, by name and content, as a search by size lists them.
fn files(contents: &[(&str, &[u8])]) -> Files {
    let root = tempfile::tempdir().unwrap();
    let found = contents
        .iter()
        .map(|(name, content)| {
            let path = root.path().join(name);
            std::fs::write(&path, content).unwrap();
            let mut entry =
                file_entry_from_metadata(&path, &std::fs::symlink_metadata(&path).unwrap());
            entry.duplicate = Some(DuplicateMember::default());
            FoundFile::of(&entry).unwrap()
        })
        .collect();
    Files { root, found }
}

impl Files {
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn listed(&self) -> Vec<String> {
        still_duplicated(&self.found, true, &AtomicBool::new(false))
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    fn compare(&mut self) {
        match compare_contents(&self.found, &AtomicBool::new(false)) {
            Comparison::Done { compared, .. } => self.found = compared,
            other => panic!("{other:?}"),
        }
    }

    /// Name, part and content of each file.
    fn members(&self) -> Vec<(String, u32, DuplicateContent)> {
        self.found
            .iter()
            .map(|file| {
                let name = Path::new(&file.path).file_name().unwrap();
                (
                    name.to_string_lossy().into_owned(),
                    file.member.part,
                    file.member.content,
                )
            })
            .collect()
    }

    /// The names whose deletion with the others of `names` would take the last copy.
    fn last(&self, names: &[&str]) -> Vec<String> {
        let doomed = names
            .iter()
            .map(|name| path_text::encode(&self.path(name)))
            .collect();
        last_copies(&self.found, &doomed, true)
            .iter()
            .map(|path| {
                Path::new(path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }
}

#[test]
fn a_deleted_copy_leaves_and_comes_back_when_the_deletion_is_undone() {
    let files = files(&[("a", b"same"), ("b", b"same"), ("c", b"same")]);
    assert_eq!(files.listed(), ["a", "b", "c"]);
    std::fs::remove_file(files.path("b")).unwrap();
    assert_eq!(files.listed(), ["a", "c"]);
    std::fs::remove_file(files.path("c")).unwrap();
    assert!(files.listed().is_empty(), "one file is no duplicate");
    std::fs::write(files.path("b"), b"same").unwrap();
    assert_eq!(files.listed(), ["a", "b"]);
}

#[test]
fn a_file_that_no_longer_matches_the_criteria_leaves() {
    let files = files(&[("a", b"same"), ("b", b"same"), ("c", b"same")]);
    std::fs::write(files.path("c"), b"longer").unwrap();
    assert_eq!(files.listed(), ["a", "b"]);
    let named = still_duplicated(&files.found, false, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        named.entries.len(),
        3,
        "a search by name alone ignores sizes"
    );
}

#[test]
fn a_file_gone_is_told_from_one_that_changed() {
    let files = files(&[
        ("a", b"same"),
        ("b", b"same"),
        ("c", b"same"),
        ("d", b"same"),
    ]);
    assert!(is_unchanged(&files.found, true));
    std::fs::remove_file(files.path("a")).unwrap();
    std::fs::write(files.path("c"), b"longer").unwrap();
    // A folder that took the name of a file is not that file.
    std::fs::remove_file(files.path("d")).unwrap();
    std::fs::create_dir(files.path("d")).unwrap();
    assert!(!is_unchanged(&files.found, true));
    let left = still_duplicated(&files.found, true, &AtomicBool::new(false)).unwrap();
    // The one copy left is listed no more, but it is not lost.
    assert!(left.entries.is_empty());
    let path = |name| files.path(name).to_string_lossy().into_owned();
    assert_eq!(
        left.lost,
        HashMap::from([
            (path("a"), Loss::Gone),
            (path("c"), Loss::Changed),
            (path("d"), Loss::Gone),
        ])
    );
}

#[test]
fn a_cancelled_check_lists_nothing_new() {
    let files = files(&[("a", b"same"), ("b", b"same")]);
    assert!(still_duplicated(&files.found, true, &AtomicBool::new(true)).is_none());
}

#[test]
fn comparing_tells_identical_files_from_the_others() {
    let mut same = files(&[("a", b"same"), ("b", b"same")]);
    same.compare();
    assert_eq!(
        same.members(),
        [("a".into(), 0, Identical), ("b".into(), 0, Identical)]
    );

    let mut mixed = files(&[
        ("a", b"1111"),
        ("b", b"2222"),
        ("c", b"2222"),
        ("d", b"2222"),
        ("e", b"3333"),
        ("f", b"3333"),
        ("g", b"another size"),
    ]);
    mixed.compare();
    assert_eq!(
        mixed.members(),
        [
            ("a".into(), 2, Different),
            ("b".into(), 0, Identical),
            ("c".into(), 0, Identical),
            ("d".into(), 0, Identical),
            ("e".into(), 1, Identical),
            ("f".into(), 1, Identical),
            ("g".into(), 2, Different),
        ]
    );
    assert_eq!(mixed.listed().len(), 7);
}

#[test]
fn a_file_unlike_the_others_stays_only_beside_copies() {
    let mut files = files(&[("a", b"same"), ("b", b"same"), ("c", b"else")]);
    files.compare();
    assert_eq!(files.listed(), ["a", "b", "c"]);
    std::fs::remove_file(files.path("b")).unwrap();
    assert!(files.listed().is_empty());
}

#[test]
fn a_group_without_any_copy_stays_to_say_so() {
    let mut files = files(&[("a", b"1111"), ("b", b"2222")]);
    files.compare();
    assert_eq!(
        files.members(),
        [("a".into(), 0, Different), ("b".into(), 0, Different)]
    );
    assert_eq!(files.listed(), ["a", "b"]);
    assert_eq!(files.last(&["b"]), ["b"]);
    std::fs::remove_file(files.path("b")).unwrap();
    assert!(files.listed().is_empty());
}

#[test]
fn a_compared_file_written_since_leaves_even_at_the_same_size() {
    let mut files = files(&[("a", b"same"), ("b", b"same"), ("c", b"same")]);
    files.compare();
    let path = files.path("c");
    std::fs::write(&path, b"diff").unwrap();
    let later = SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(files.listed(), ["a", "b"]);
}

#[test]
fn a_cancelled_comparison_says_nothing() {
    let files = files(&[("a", b"same"), ("b", b"same")]);
    assert_eq!(
        compare_contents(&files.found, &AtomicBool::new(true)),
        Comparison::Cancelled
    );
}

#[cfg(windows)]
#[test]
fn a_group_with_a_file_online_only_is_not_compared_unless_its_size_tells() {
    use super::super::content_tests::leave_online;
    let mut files = files(&[("a", b"same"), ("b", b"same"), ("c", b"longer")]);
    let path = |file: &FoundFile| path_text::decode(&file.path);
    leave_online(&path(&files.found[2]));
    files.compare();
    assert_eq!(files.found.len(), 3);
    leave_online(&path(&files.found[0]));
    assert_eq!(
        compare_contents(&files.found, &AtomicBool::new(false)),
        Comparison::OnlineOnly(1)
    );
}

#[test]
fn a_deletion_that_leaves_a_copy_is_allowed() {
    let files = files(&[("a", b"same"), ("b", b"same"), ("c", b"same")]);
    assert!(files.last(&["a"]).is_empty());
    assert!(files.last(&["a", "c"]).is_empty());
    assert_eq!(files.last(&["a", "b", "c"]), ["a"]);
}

#[test]
fn a_copy_gone_or_changed_since_the_search_saves_nothing() {
    let files = files(&[("a", b"same"), ("b", b"same"), ("c", b"same")]);
    std::fs::remove_file(files.path("b")).unwrap();
    assert!(files.last(&["a"]).is_empty());
    std::fs::write(files.path("c"), b"changed").unwrap();
    assert_eq!(files.last(&["a"]), ["a"]);
}

#[test]
fn each_file_unlike_the_others_is_a_last_copy() {
    let mut files = files(&[
        ("a", b"same"),
        ("b", b"same"),
        ("c", b"else"),
        ("d", b"four"),
    ]);
    files.compare();
    assert!(files.last(&["a"]).is_empty());
    assert_eq!(files.last(&["a", "c", "d"]), ["c", "d"]);
}

#[test]
fn a_second_path_to_the_deleted_file_is_no_copy() {
    let mut files = files(&[("a", b"same")]);
    std::fs::hard_link(files.path("a"), files.path("b")).unwrap();
    let mut second = files.found[0].clone();
    second.path = path_text::encode(&files.path("b"));
    files.found.push(second);
    assert_eq!(files.listed(), ["a", "b"]);
    assert_eq!(files.last(&["a"]), ["a"]);
}

#[test]
fn only_the_names_of_one_file_are_one_file() {
    let files = files(&[("a", b"same"), ("other", b"same")]);
    std::fs::hard_link(files.path("a"), files.path("b")).unwrap();
    let paths: Vec<String> = ["a", "b", "other", "gone"]
        .map(|name| path_text::encode(&files.path(name)))
        .into();
    let one = |indices: &[usize], cancelled: bool| {
        is_one_file(
            indices.iter().map(|index| paths[*index].as_str()),
            &AtomicBool::new(cancelled),
        )
    };
    assert!(one(&[0, 1], false));
    assert!(!one(&[0, 1, 2], false));
    assert!(!one(&[0, 1, 3], false));
    assert!(!one(&[0], false));
    assert!(!one(&[0, 1], true));
}

#[test]
fn a_file_gone_during_a_comparison_makes_its_group_not_compared_once_back() {
    let mut files = files(&[
        ("a", b"same"),
        ("b", b"same"),
        ("c", b"also"),
        ("d", b"same"),
    ]);
    std::fs::remove_file(files.path("c")).unwrap();
    let Comparison::Done { compared, gone } =
        compare_contents(&files.found, &AtomicBool::new(false))
    else {
        panic!("not compared");
    };
    assert_eq!((compared.len(), gone.len()), (3, 1));
    files.found = compared;
    let (none, lost) = take_back(gone.clone(), true);
    assert!(none.is_empty());
    assert_eq!(lost.get(&gone[0].path), Some(&Loss::Gone));

    std::fs::write(files.path("c"), b"also").unwrap();
    let (returned, _) = take_back(gone, true);
    // Written over since the search, it was compared with a size of its own.
    files.found[2].size += 1;
    add_missed(&mut files.found, returned, true);
    let expected = ["a", "b", "c"].map(|name| (name.to_owned(), 0, DuplicateContent::NotCompared));
    assert_eq!(files.members(), expected);
    assert_eq!(files.listed(), ["a", "b", "c"]);
}

/// The disk compared does not answer: the other tabs read their files again all the same.
#[test]
fn a_comparison_on_a_stalled_disk_leaves_the_shared_threads_to_the_other_tabs() {
    let files = &files(&[("a", b"same"), ("b", b"same")]);
    let turn = Turns::with(|_| false, |_| 1).of(files.root.path());
    let compared = (0..200)
        .map(|_| {
            let path = files.path("a");
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            ScannedFile {
                path,
                size: metadata.len(),
                modified: metadata.modified().ok(),
                turn: turn.clone(),
            }
        })
        .collect();
    let progress = Mutex::new(DuplicatesProgress::default());
    let cancel = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let listed = turn.read(|| {
            scope.spawn(|| {
                in_own_pool(|| identical_files(vec![(4, compared)], false, &progress, &cancel))
            });
            // Long enough for its threads to take the files.
            std::thread::sleep(std::time::Duration::from_millis(200));
            let (send, answer) = std::sync::mpsc::channel();
            scope.spawn(move || send.send(files.listed()));
            answer.recv_timeout(std::time::Duration::from_secs(10))
        });
        assert_eq!(listed.unwrap(), ["a", "b"]);
    });
}

#[test]
fn a_file_of_a_share_mounted_twice_is_no_copy_of_itself() {
    let file = |path: &str, size, modified| FoundFile {
        path: path.into(),
        size,
        modified,
        member: DuplicateMember::default(),
    };
    let identity =
        |volume, number| crate::platform::FileIdentity::from_native(volume, [number; 16], 3);
    let on_network = |path: &str| path.starts_with("share");
    let (nfs, smb) = (file("share1/a", 5, 10), file("share2/a", 5, 10));
    let twice = |one, other| is_seen_twice(one, other, on_network);
    assert!(twice((&nfs, identity(1, 7)), (&smb, identity(2, 7))));
    // Another file, one written at another time, and disks whose numbers mean nothing.
    assert!(!twice((&nfs, identity(1, 7)), (&smb, identity(2, 8))));
    let later = file("share2/a", 5, 11);
    assert!(!twice((&nfs, identity(1, 7)), (&later, identity(2, 7))));
    let local = file("disk/a", 5, 10);
    assert!(!twice((&nfs, identity(1, 7)), (&local, identity(2, 7))));
}
