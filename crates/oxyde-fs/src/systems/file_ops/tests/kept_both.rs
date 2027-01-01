//! « Keep both »: the item that arrives takes a free name, the one already there is not
//! touched.
use super::*;
use crate::systems::file_ops::ItemOutcome;
use crate::systems::given_names::latecomer;
use crate::systems::path_parents::HeldParents;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use ConflictAction::{KeepBoth, Replace, Skip};

/// Each file below `root` with its content, and each folder.
pub(super) fn tree(root: &Path) -> BTreeMap<String, String> {
    let below = walkdir::WalkDir::new(root).min_depth(1).into_iter();
    let below = below.map(Result::unwrap).map(|entry| {
        let path = entry.path().strip_prefix(root).unwrap();
        let content = match entry.file_type().is_file() {
            true => fs::read_to_string(entry.path()).unwrap(),
            false => "/".into(),
        };
        (path.to_string_lossy().replace('\\', "/"), content)
    });
    below.collect()
}

/// Creates each file with its content; a name ending with `/` is a folder.
pub(super) fn plant(root: &Path, items: &[(&str, &str)]) {
    for (path, content) in items {
        let place = root.join(path);
        if path.ends_with('/') {
            fs::create_dir_all(place).unwrap();
        } else {
            fs::create_dir_all(place.parent().unwrap()).unwrap();
            fs::write(place, content).unwrap();
        }
    }
}

pub(super) fn planted(items: &[(&str, &str)]) -> BTreeMap<String, String> {
    let root = tempfile::tempdir().unwrap();
    plant(root.path(), items);
    tree(root.path())
}

struct Transfer {
    root: tempfile::TempDir,
    op: Arc<Mutex<FileOperation>>,
    history: Arc<HistoryManager>,
    runtime: tokio::runtime::Runtime,
}

impl Transfer {
    /// Transfers `sources` of `from`, planted with `items`, to `to`, planted with `there`.
    fn run(
        kind: FileOpType,
        items: &[(&str, &str)],
        there: &[(&str, &str)],
        sources: &[&str],
        decisions: &[(&str, ConflictAction)],
    ) -> Self {
        Self::prepared(kind, items, there, sources, decisions, |_| {})
    }

    fn prepared(
        kind: FileOpType,
        items: &[(&str, &str)],
        there: &[(&str, &str)],
        sources: &[&str],
        decisions: &[(&str, ConflictAction)],
        prepare: impl FnOnce(&Path),
    ) -> Self {
        let root = tempfile::tempdir().unwrap();
        let (from, to) = (root.path().join("from"), root.path().join("to"));
        plant(root.path(), &[("from/", ""), ("to/", "")]);
        plant(&from, items);
        plant(&to, there);
        prepare(&to);
        let named = |name: &str| name.split('/').fold(from.clone(), |path, it| path.join(it));
        let decided = decisions
            .iter()
            .map(|(name, action)| (named(name).to_string_lossy().into_owned(), *action));
        let op = FileOperation::new(
            kind,
            sources.iter().map(|name| named(name)).collect(),
            Some(to),
            Some(decided.collect()),
        );
        let transfer = Self {
            root,
            op: Arc::new(Mutex::new(op)),
            history: Arc::new(HistoryManager::new()),
            runtime: tokio::runtime::Runtime::new().unwrap(),
        };
        let run =
            FileOperationManager::execute_operation(transfer.history.clone(), transfer.op.clone());
        transfer.runtime.block_on(run);
        assert_eq!(transfer.op.lock().unwrap().status, OpStatus::Completed);
        transfer
    }

    fn from(&self) -> BTreeMap<String, String> {
        tree(&self.root.path().join("from"))
    }

    fn to(&self) -> BTreeMap<String, String> {
        tree(&self.root.path().join("to"))
    }

    /// The name each source was given, all of them transferred.
    fn names(&self) -> Vec<String> {
        let op = self.op.lock().unwrap();
        assert_eq!(op.processed_files, op.total_files);
        assert_eq!(op.processed_bytes, op.total_bytes);
        let destinations = op.item_destinations();
        op.sources
            .iter()
            .zip(op.item_states())
            .map(|(source, state)| {
                assert_eq!(state, ItemOutcome::Completed, "{source:?}");
                let name = destinations[source].file_name().unwrap();
                name.to_string_lossy().into_owned()
            })
            .collect()
    }

    /// Undoes then does again, twice, what left `from` and `to` as they are.
    fn there_and_back(&self, items: &[(&str, &str)], there: &[(&str, &str)]) {
        let (from, to) = (self.from(), self.to());
        for _ in 0..2 {
            let undo = crate::commands::ops::undo_last_action(&self.history);
            self.runtime.block_on(undo).unwrap();
            assert_eq!(self.from(), planted(items));
            assert_eq!(self.to(), planted(there));
            let redo = crate::commands::ops::redo_last_action(&self.history);
            self.runtime.block_on(redo).unwrap();
            assert_eq!((self.from(), self.to()), (from.clone(), to.clone()));
        }
    }
}

fn identity(path: &Path) -> crate::platform::FileIdentity {
    let parents = HeldParents::new(path).unwrap();
    let path = parents.resolved_path(path).unwrap();
    let item = platform().track_source_item(parents.directory(), &path);
    platform().file_identity(&item.unwrap()).unwrap()
}

#[test]
fn a_file_kept_with_another_is_numbered_and_undo_and_redo_follow_it() {
    let items = [("a.txt", "new"), ("b.tar.gz", "new"), ("c", "new")];
    let there = [
        ("a.txt", "old"),
        ("a (2).txt", "older"),
        ("b.tar.gz", "old"),
    ];
    let decisions = [("a.txt", KeepBoth), ("b.tar.gz", KeepBoth), ("c", KeepBoth)];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let sources = ["a.txt", "b.tar.gz", "c"];
        let transfer = Transfer::run(kind.clone(), &items, &there, &sources, &decisions);
        let mut expected = planted(&there);
        for name in ["a (3).txt", "b (2).tar.gz", "c"] {
            expected.insert(name.into(), "new".into());
        }
        assert_eq!(transfer.to(), expected);
        assert_eq!(transfer.names(), ["a (3).txt", "b (2).tar.gz", "c"]);
        assert_eq!(
            transfer.from().len(),
            [3, 0][usize::from(kind == FileOpType::Move)]
        );
        let history = transfer.history.get_state();
        let overwritten = history.undo_stack[0].details.overwritten_files.as_ref();
        assert!(overwritten.unwrap().is_empty());
        transfer.there_and_back(&items, &there);
    }
}

#[test]
fn a_folder_kept_with_another_arrives_whole_whatever_its_children_were_to_do() {
    let items = [("d/a.txt", "new"), ("d/sub/b.txt", "new"), ("d/vide/", "")];
    let there = [("d/a.txt", "old"), ("d/sub/b.txt", "old")];
    let decisions = [("d", KeepBoth), ("d/a.txt", Skip), ("d/sub/b.txt", Replace)];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let transfer = Transfer::run(kind.clone(), &items, &there, &["d"], &decisions);
        let arrived = [
            ("d (2)/a.txt", "new"),
            ("d (2)/sub/b.txt", "new"),
            ("d (2)/vide/", ""),
        ];
        assert_eq!(transfer.to(), planted(&[&there[..], &arrived].concat()));
        assert_eq!(transfer.names(), ["d (2)"]);
        assert_eq!(transfer.from().is_empty(), kind == FileOpType::Move);
        transfer.there_and_back(&items, &there);
    }
}

#[test]
fn a_move_that_keeps_both_renames_on_its_volume() {
    let items = [("d/a.txt", "new"), ("f.txt", "new")];
    let there = [("d/", ""), ("f.txt", "old")];
    let root = tempfile::tempdir().unwrap();
    plant(root.path(), &items);
    let (folder, file) = (root.path().join("d"), root.path().join("f.txt"));
    let known = [identity(&folder), identity(&file)];
    let to = root.path().join("to");
    fs::create_dir(&to).unwrap();
    plant(&to, &there);
    let sources = vec![folder, file];
    let decided = sources
        .iter()
        .map(|path| (path.to_string_lossy().into(), KeepBoth));
    let decided = Some(decided.collect());
    FileOperationManager::perform_copy(&operation(), sources, Some(to.clone()), true, decided)
        .unwrap();
    assert_eq!(identity(&to.join("d (2)")), known[0]);
    assert_eq!(identity(&to.join("f (2).txt")), known[1]);
}

#[test]
fn each_item_of_a_merged_folder_follows_its_own_decision() {
    // `a (2).txt` arrives too: the name of `a.txt` leaves it its own.
    let items = [
        ("d/a.txt", "new"),
        ("d/a (2).txt", "new too"),
        ("d/b.txt", "new"),
        ("d/c.txt", "new"),
        ("d/seul.txt", "new"),
        ("d/sub/x.txt", "new"),
        ("d/sub/deep/y.txt", "new"),
    ];
    let there = [
        ("d/a.txt", "old"),
        ("d/b.txt", "old"),
        ("d/c.txt", "old"),
        ("d/sub/x.txt", "old"),
    ];
    let decisions = [
        ("d", Replace),
        ("d/a.txt", KeepBoth),
        ("d/b.txt", Replace),
        ("d/c.txt", Skip),
        ("d/sub", KeepBoth),
    ];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let transfer = Transfer::run(kind.clone(), &items, &there, &["d"], &decisions);
        let expected = planted(&[
            ("d/a.txt", "old"),
            ("d/a (2).txt", "new too"),
            ("d/a (3).txt", "new"),
            ("d/b.txt", "new"),
            ("d/c.txt", "old"),
            ("d/seul.txt", "new"),
            ("d/sub/x.txt", "old"),
            ("d/sub (2)/x.txt", "new"),
            ("d/sub (2)/deep/y.txt", "new"),
        ]);
        assert_eq!(transfer.to(), expected);
        if kind == FileOpType::Move {
            assert_eq!(transfer.from(), planted(&[("d/c.txt", "new")]));
        }
        let op = transfer.op.lock().unwrap();
        assert_eq!(op.processed_files, op.total_files);
        // Skipped in part.
        assert_eq!(op.item_states(), [ItemOutcome::Partial]);
    }
}

#[test]
fn a_file_and_a_folder_of_one_name_are_both_kept() {
    let items = [("x", "file"), ("y/a.txt", "folder")];
    let there = [("x/b.txt", "folder"), ("y", "file")];
    let decisions = [("x", KeepBoth), ("y", KeepBoth)];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let transfer = Transfer::run(kind, &items, &there, &["x", "y"], &decisions);
        let arrived = [("x (2)", "file"), ("y (2)/a.txt", "folder")];
        assert_eq!(transfer.to(), planted(&[&there[..], &arrived].concat()));
        assert_eq!(transfer.names(), ["x (2)", "y (2)"]);
        transfer.there_and_back(&items, &there);
    }
}

#[test]
fn sources_of_one_name_each_take_theirs() {
    let items = [
        ("1/a.txt", "one"),
        ("2/a.txt", "two"),
        ("3/A (2).TXT", "three"),
        ("1/d/x", "one"),
        ("2/d/x", "two"),
    ];
    let there = [("a.txt", "old"), ("d/x", "old")];
    let sources = ["1/a.txt", "2/a.txt", "3/A (2).TXT", "1/d", "2/d"];
    let decisions = sources.map(|name| (name, KeepBoth));
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let transfer = Transfer::run(kind, &items, &there, &sources, &decisions);
        let expected = ["a (3).txt", "a (4).txt", "A (2).TXT", "d (2)", "d (3)"];
        assert_eq!(transfer.names(), expected);
        assert_eq!(transfer.to()["a (4).txt"], "two");
        assert_eq!(transfer.to()["d (3)/x"], "two");
        transfer.there_and_back(&items, &there);
    }
}

#[test]
fn one_replaces_and_the_other_of_its_name_is_kept() {
    let items = [("1/a.txt", "one"), ("2/a.txt", "two")];
    let decisions = [("1/a.txt", Replace), ("2/a.txt", KeepBoth)];
    let sources = ["1/a.txt", "2/a.txt"];
    let transfer = Transfer::run(
        FileOpType::Copy,
        &items,
        &[("a.txt", "old")],
        &sources,
        &decisions,
    );
    let expected = planted(&[("a.txt", "one"), ("a (2).txt", "two")]);
    assert_eq!(transfer.to(), expected);
}

#[test]
fn trash_items_of_one_original_name_need_one_each() {
    use crate::models::transaction::HistoryFileIdentity;
    use crate::platform::TrashTransferEntry;
    let root = tempfile::tempdir().unwrap();
    let (trash, to) = (root.path().join("trash"), root.path().join("to"));
    plant(&trash, &[("$R1", "one"), ("$R2", "two")]);
    plant(&to, &[("a.txt", "old")]);
    let sources = vec![trash.join("$R1"), trash.join("$R2")];
    let entry = |path: &PathBuf| TrashTransferEntry {
        path: path.clone(),
        original_path: "somewhere/a.txt".into(),
        metadata_path: PathBuf::new(),
        metadata_identity: HistoryFileIdentity::from_file(&fs::File::open(path).unwrap()).unwrap(),
        metadata_hash: String::new(),
    };
    let entries: Vec<_> = sources.iter().map(entry).collect();
    let transfer = |decision| {
        let decided = sources
            .iter()
            .map(|path| (path.to_string_lossy().into_owned(), decision));
        let resolutions = Some(decided.collect());
        let to = Some(to.clone());
        let op = FileOperation::new(FileOpType::Copy, sources.clone(), to.clone(), None);
        FileOperationManager::perform_copy_real(
            &Arc::new(Mutex::new(op)),
            sources.clone(),
            to,
            false,
            resolutions,
            &entries,
            None,
        )
    };
    transfer(KeepBoth).unwrap();
    let kept = [("a.txt", "old"), ("a (2).txt", "one"), ("a (3).txt", "two")];
    assert_eq!(tree(&to), planted(&kept));
    transfer(Replace).unwrap();
    let replaced = [
        ("a.txt", "one"),
        ("a (2).txt", "one"),
        ("a (3).txt", "two"),
        ("a (4).txt", "two"),
    ];
    assert_eq!(tree(&to), planted(&replaced));
}

#[test]
fn a_name_taken_meanwhile_gives_way_to_the_next_one() {
    let items = [("a.txt", "new"), ("d/x.txt", "new"), ("d/sub/y.txt", "new")];
    let there = [("a.txt", "old"), ("d/x.txt", "old")];
    let decisions = [("a.txt", KeepBoth), ("d", KeepBoth)];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for with_folders in [false, true] {
            // Two names in a row for the first item, the first choice only for the second.
            let sources = ["a.txt", "d"];
            let transfer =
                Transfer::prepared(kind.clone(), &items, &there, &sources, &decisions, |to| {
                    latecomer::comes(to, 3, with_folders)
                });
            let (names, to) = (transfer.names(), transfer.to());
            assert_eq!(to["a.txt"], "old");
            assert_eq!(to["d/x.txt"], "old");
            assert_eq!(to[&names[0]], "new", "{names:?} {to:?}");
            assert_eq!(to[&format!("{}/x.txt", names[1])], "new");
            assert_eq!(to[&format!("{}/sub/y.txt", names[1])], "new");
            let late = if with_folders { "/" } else { "latecomer" };
            assert_eq!(to.values().filter(|content| *content == late).count(), {
                let folders = names[1..].len() + ["d", "d/sub"].len();
                if with_folders {
                    3 + folders
                } else {
                    3
                }
            });
            assert_eq!(transfer.from().is_empty(), kind == FileOpType::Move);
        }
    }
}

#[test]
fn a_copy_beside_its_source_takes_the_next_name_too() {
    let root = tempfile::tempdir().unwrap();
    plant(root.path(), &[("a.txt", "a"), ("d/x.txt", "x")]);
    latecomer::comes(root.path(), 2, false);
    let sources = vec![root.path().join("a.txt"), root.path().join("d")];
    let target = Some(root.path().to_path_buf());
    FileOperationManager::perform_copy(&operation(), sources, target, false, None).unwrap();
    let expected = planted(&[
        ("a.txt", "a"),
        ("a - Copie.txt", "latecomer"),
        ("a - Copie (2).txt", "a"),
        ("d/x.txt", "x"),
        ("d - Copie", "latecomer"),
        ("d - Copie (2)/x.txt", "x"),
    ]);
    assert_eq!(tree(root.path()), expected);
}

#[test]
fn names_differ_whatever_their_case() {
    let items = [("1/Été.txt", "one"), ("2/été.txt", "two")];
    let there = [("Été.txt", "old"), ("été.txt", "old")];
    let sources = ["1/Été.txt", "2/été.txt"];
    let decisions = sources.map(|name| (name, KeepBoth));
    let transfer = Transfer::run(FileOpType::Copy, &items, &there, &sources, &decisions);
    assert_eq!(transfer.names(), ["Été (2).txt", "été (3).txt"]);
}

#[cfg(unix)]
#[test]
fn links_are_kept_as_other_items() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let to = root.path().join("to");
    plant(root.path(), &[("d/", ""), ("to/d/lien", "old")]);
    symlink("cible", root.path().join("d/lien")).unwrap();
    symlink("nulle part", root.path().join("casse")).unwrap();
    symlink("ailleurs", to.join("casse")).unwrap();
    for (is_move, number) in [(false, 2), (true, 3)] {
        let sources = vec![root.path().join("d"), root.path().join("casse")];
        let decided = [
            (sources[0].clone(), Replace),
            (sources[0].join("lien"), KeepBoth),
            (sources[1].clone(), KeepBoth),
        ];
        let decided = decided.map(|(path, action)| (path.to_string_lossy().into_owned(), action));
        let decided = Some(HashMap::from(decided));
        FileOperationManager::perform_copy(
            &operation(),
            sources,
            Some(to.clone()),
            is_move,
            decided,
        )
        .unwrap();
        let link = |name: String| fs::read_link(to.join(name)).unwrap();
        assert_eq!(link(format!("d/lien ({number})")), Path::new("cible"));
        assert_eq!(link(format!("casse ({number})")), Path::new("nulle part"));
        assert_eq!(link("casse".into()), Path::new("ailleurs"));
    }
    assert_eq!(tree(&to)["d/lien"], "old");
    assert!(!root.path().join("d").exists());
}

/// Windows renames no folder while a program holds one of its files.
#[cfg(windows)]
#[test]
fn a_folder_moved_item_by_item_goes_under_the_name_it_was_given() {
    let root = tempfile::tempdir().unwrap();
    let to = root.path().join("to");
    // The second item is called as the first would be.
    let items = [("d/a.txt", "new"), ("d/sub/b.txt", "new"), ("1/d (2)", "")];
    plant(root.path(), &items);
    plant(&to, &[("d/a.txt", "old")]);
    let held = fs::File::open(root.path().join("d/a.txt")).unwrap();
    let sources = vec![root.path().join("d"), root.path().join("1/d (2)")];
    let decided = HashMap::from([(sources[0].to_string_lossy().into_owned(), KeepBoth)]);
    FileOperationManager::perform_copy(
        &operation(),
        sources,
        Some(to.clone()),
        true,
        Some(decided),
    )
    .unwrap();
    drop(held);
    let expected = planted(&[
        ("d/a.txt", "old"),
        ("d (2)", ""),
        ("d (3)/a.txt", "new"),
        ("d (3)/sub/b.txt", "new"),
    ]);
    assert_eq!(tree(&to), expected);
    assert!(!root.path().join("d").exists());
}

#[cfg(unix)]
#[test]
fn a_folder_moved_to_another_volume_follows_the_name_it_takes_at_last() {
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let items = [("d/a.txt", "new"), ("d/sub/b.txt", "new"), ("f.txt", "new")];
    let there = [("d/a.txt", "old"), ("f.txt", "old")];
    plant(root.path(), &items);
    plant(other.path(), &there);
    latecomer::comes(other.path(), 2, true);
    let sources = vec![root.path().join("d"), root.path().join("f.txt")];
    let decided = sources
        .iter()
        .map(|path| (path.to_string_lossy().into(), KeepBoth));
    let decided = Some(decided.collect());
    let target = Some(other.path().to_path_buf());
    let op = FileOperation::new(FileOpType::Move, sources, target, decided);
    let op = Arc::new(Mutex::new(op));
    let history = Arc::new(HistoryManager::new());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(FileOperationManager::execute_operation(
        history.clone(),
        op.clone(),
    ));
    assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
    let late = [("d (2)/", ""), ("f (2).txt/", "")];
    let arrived = [
        ("d (3)/a.txt", "new"),
        ("d (3)/sub/b.txt", "new"),
        ("f (3).txt", "new"),
    ];
    let expected = planted(&[&there[..], &late, &arrived].concat());
    assert_eq!(tree(other.path()), expected);
    assert!(tree(root.path()).is_empty());
    for _ in 0..2 {
        runtime
            .block_on(crate::commands::ops::undo_last_action(&history))
            .unwrap();
        assert_eq!(tree(root.path()), planted(&items));
        assert_eq!(tree(other.path()), planted(&[&there[..], &late].concat()));
        runtime
            .block_on(crate::commands::ops::redo_last_action(&history))
            .unwrap();
        assert!(tree(root.path()).is_empty());
        assert_eq!(tree(other.path()), expected);
    }
}
