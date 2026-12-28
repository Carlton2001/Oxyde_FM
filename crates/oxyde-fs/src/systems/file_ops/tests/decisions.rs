//! What the user decided holds: nothing is replaced that they were not asked about, and what
//! they skipped stays, whatever its folder becomes.
use super::kept_both::{plant, planted, tree};
use super::*;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use ConflictAction::{KeepBoth, Replace, Skip};

/// `from` and `to`, planted, and what the interface decides about the conflicts it finds.
struct Merge {
    root: tempfile::TempDir,
    sources: Vec<PathBuf>,
    decided: HashMap<String, ConflictAction>,
}

impl Merge {
    fn new(items: &[(&str, &str)], there: &[(&str, &str)], sources: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        plant(root.path(), &[("from/", ""), ("to/", "")]);
        plant(&root.path().join("from"), items);
        plant(&root.path().join("to"), there);
        let from = root.path().join("from");
        let sources = sources.iter().map(|name| below(&from, name)).collect();
        Self {
            root,
            sources,
            decided: HashMap::new(),
        }
    }

    fn from(&self) -> PathBuf {
        self.root.path().join("from")
    }

    fn to(&self) -> PathBuf {
        self.root.path().join("to")
    }

    /// Asks about each conflict, by the path of its source below `from`.
    fn asking(mut self, answer: impl Fn(&str) -> ConflictAction) -> Self {
        let text = |path: &PathBuf| path.to_string_lossy().into_owned();
        let sources = self.sources.iter().map(text).collect();
        let check = crate::commands::ops::check_conflicts(sources, text(&self.to()));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let from = text(&self.from());
        for conflict in runtime.block_on(check).unwrap() {
            let path = conflict.source.path;
            let name = path[from.len() + 1..].replace('\\', "/");
            self.decided.insert(path, answer(&name));
        }
        self
    }

    fn operation(&self, kind: FileOpType) -> FileOperation {
        let decided = Some(self.decided.clone());
        FileOperation::new(kind, self.sources.clone(), Some(self.to()), decided)
    }

    /// Through the queue, as the interface transfers.
    fn queue(&self, kind: FileOpType) -> OpStatus {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let manager = FileOperationManager::new();
        let id = manager.queue_operation_on(
            runtime.handle(),
            Arc::new(HistoryManager::new()),
            self.operation(kind),
        );
        loop {
            let status = manager.get_operation(&id).unwrap().status;
            if FileOperationManager::is_final(&status) {
                return status;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn trees(&self) -> [BTreeMap<String, String>; 2] {
        [tree(&self.from()), tree(&self.to())]
    }
}

fn below(root: &Path, name: &str) -> PathBuf {
    name.split('/')
        .fold(root.to_path_buf(), |path, it| path.join(it))
}

/// A name that no text represents.
fn unspeakable(first: char) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec([first.to_string().as_bytes(), b"\xff.txt"].concat())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let name = [first as u16, 0xD800].into_iter();
        OsString::from_wide(&name.chain(".txt".encode_utf16()).collect::<Vec<_>>())
    }
}

#[test]
fn a_name_that_is_no_text_follows_its_own_decision_below_a_merged_folder() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let merge = Merge::new(&[("d/z", "new")], &[("d/z", "old")], &["d"]);
        let [skipped, kept] = ['s', 'k'].map(unspeakable);
        for name in [&skipped, &kept] {
            fs::write(merge.from().join("d").join(name), "new").unwrap();
            fs::write(merge.to().join("d").join(name), "old").unwrap();
        }
        let merge = merge.asking(|name| match name {
            "d" | "d/z" => Replace,
            name if name.starts_with("d/s") => Skip,
            _ => KeepBoth,
        });
        assert_eq!(merge.decided.len(), 4);
        assert_eq!(merge.queue(kind.clone()), OpStatus::Completed);
        let read = |name: &OsString| fs::read(merge.to().join("d").join(name)).unwrap();
        assert_eq!(read(&"z".into()), b"new");
        assert_eq!(
            (read(&skipped), read(&kept)),
            (b"old".into(), b"old".into())
        );
        let mut numbered = kept.clone().into_encoded_bytes();
        numbered.truncate(numbered.len() - ".txt".len());
        numbered.extend(b" (2).txt");
        // The bytes come from a name of this system, cut before an ASCII character.
        let numbered = unsafe { OsString::from_encoded_bytes_unchecked(numbered) };
        assert_eq!(read(&numbered), b"new");
        let source = merge.from().join("d");
        assert!(source.join(&skipped).exists());
        assert_eq!(source.join(&kept).exists(), kind == FileOpType::Copy);
    }
}

#[test]
fn a_file_that_came_after_the_question_is_not_replaced_with_its_folder() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let items = [("d/a", "new"), ("d/sub/b", "new")];
        let merge = Merge::new(&items, &[("d/a", "old"), ("d/sub/", "")], &["d"]);
        let merge = merge.asking(|_| Replace);
        plant(&merge.to(), &[("d/sub/b", "late")]);
        let status = merge.queue(kind);
        assert!(matches!(status, OpStatus::Error(_)), "{status:?}");
        let there = [("d/a", "old"), ("d/sub/b", "late")];
        assert_eq!(merge.trees(), [planted(&items), planted(&there)]);
    }
}

#[test]
fn a_file_that_came_after_the_check_stops_the_transfer_before_any_effect() {
    let items = [("d/a", "new"), ("d/sub/b", "new")];
    let merge = Merge::new(&items, &[("d/a", "old"), ("d/sub/", "")], &["d"]);
    let merge = merge.asking(|_| Replace);
    plant(&merge.to(), &[("d/sub/b", "late")]);
    let op = Arc::new(Mutex::new(merge.operation(FileOpType::Copy)));
    let (sources, decided) = (merge.sources.clone(), Some(merge.decided.clone()));
    FileOperationManager::perform_copy(&op, sources, Some(merge.to()), false, decided).unwrap_err();
    let there = [("d/a", "old"), ("d/sub/b", "late")];
    assert_eq!(merge.trees(), [planted(&items), planted(&there)]);
}

#[test]
fn a_skipped_folder_keeps_what_the_other_one_lacks() {
    let items = [
        ("d/a", "new"),
        ("d/seul", "new"),
        ("d/sub/b", "new"),
        ("d/sub/seul", "new"),
        ("d/sub/neuf/c", "new"),
        ("e", "new"),
    ];
    let there = [("d/a", "old"), ("d/sub/b", "old")];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let merge = Merge::new(&items, &there, &["d", "e"]).asking(|name| match name {
            "d" | "d/a" => Replace,
            _ => Skip,
        });
        assert_eq!(merge.queue(kind.clone()), OpStatus::Completed);
        let arrived = [
            ("d/a", "new"),
            ("d/seul", "new"),
            ("d/sub/b", "old"),
            ("e", "new"),
        ];
        let left = [
            ("d/sub/b", "new"),
            ("d/sub/seul", "new"),
            ("d/sub/neuf/c", "new"),
        ];
        let stays: &[_] = match kind {
            FileOpType::Move => &left,
            _ => &items,
        };
        assert_eq!(merge.trees(), [planted(stays), planted(&arrived)]);
    }
}

#[test]
fn what_is_decided_apart_goes_from_a_folder_that_stays() {
    let items = [
        ("d/a", "new"),
        ("d/k/x", "new"),
        ("d/seul", "new"),
        ("d/sub/b", "new"),
        ("d/sub/c", "new"),
    ];
    let there = [
        ("d/a", "old"),
        ("d/k/x", "old"),
        ("d/sub/b", "old"),
        ("d/sub/c", "old"),
    ];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let merge = Merge::new(&items, &there, &["d"]).asking(|name| match name {
            "d/sub/b" => Replace,
            "d/a" | "d/k" => KeepBoth,
            _ => Skip,
        });
        assert_eq!(merge.queue(kind.clone()), OpStatus::Completed);
        let arrived = planted(&[
            ("d/a", "old"),
            ("d/a (2)", "new"),
            ("d/k/x", "old"),
            ("d/k (2)/x", "new"),
            ("d/sub/b", "new"),
            ("d/sub/c", "old"),
        ]);
        let left = [("d/seul", "new"), ("d/sub/c", "new")];
        let stays: &[_] = match kind {
            FileOpType::Move => &left,
            _ => &items,
        };
        assert_eq!(merge.trees(), [planted(stays), arrived]);
    }
}

/// The other folder went away since the question: what was skipped does not follow by a rename
/// of the whole.
#[test]
fn a_folder_with_something_skipped_never_moves_whole() {
    let items = [("d/a", "new"), ("d/b", "new"), ("e/c", "new")];
    let there = [("d/a", "old"), ("d/b", "old"), ("e/c", "old")];
    let merge = Merge::new(&items, &there, &["d", "e"]).asking(|name| match name {
        "d" | "d/a" => Replace,
        _ => Skip,
    });
    fs::remove_dir_all(merge.to()).unwrap();
    fs::create_dir(merge.to()).unwrap();
    assert_eq!(merge.queue(FileOpType::Move), OpStatus::Completed);
    let stays = [("d/b", "new"), ("e/c", "new")];
    let arrived = [("d/a", "new")];
    assert_eq!(merge.trees(), [planted(&stays), planted(&arrived)]);
}

/// Below two roots of one name but another case, which some volumes hold as one folder.
#[test]
fn roots_that_differ_by_case_share_the_free_names_of_the_folder_they_reach() {
    let items = [("1/D/a.txt", "one"), ("2/d/a.txt", "two")];
    let merge = Merge::new(&items, &[("d/a.txt", "old")], &["1/D", "2/d"]);
    if !merge.to().join("D").exists() {
        return;
    }
    let merge = merge.asking(|name| match name {
        "1/D" | "2/d" => Replace,
        _ => KeepBoth,
    });
    assert_eq!(merge.decided.len(), 4);
    assert_eq!(merge.queue(FileOpType::Copy), OpStatus::Completed);
    let there = [
        ("d/a.txt", "old"),
        ("d/a (2).txt", "one"),
        ("d/a (3).txt", "two"),
    ];
    assert_eq!(merge.trees()[1], planted(&there));
}
