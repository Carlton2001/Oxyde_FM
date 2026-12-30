//! Transfers into and out of a folder closed to the user, continued as administrator.
use super::*;
use crate::closed_folder::{everywhere_at_home, Closed, Side};
use crate::models::transaction::{HistoryReach, Transaction};
use crate::models::ConflictAction;
use crate::systems::file_ops::agreement::Authority;
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;

#[path = "administered/deletion.rs"]
mod deletion;
#[path = "administered/extraction.rs"]
mod extraction;
#[path = "administered/undo.rs"]
mod undo;

const AGREES: FailureAnswer = FailureAnswer::Administrator { owner: None };

type Answer = Result<Arc<Side>, AdministratorError>;

/// Runs as the operation wonders whether a change needs an administrator.
type Meanwhile = Box<dyn Fn(ProtectedChange<'_>) + Send + Sync>;

/// The system, whose user answers `answers` in turn.
struct System {
    closed: Arc<Closed>,
    answers: Mutex<VecDeque<Answer>>,
    asked: AtomicUsize,
    meanwhile: Option<Meanwhile>,
    /// What they recycle goes to the user's bin.
    recycles: bool,
}

impl System {
    fn new(closed: &Arc<Closed>, answers: impl IntoIterator<Item = Answer>) -> Arc<Self> {
        Arc::new(Self {
            closed: closed.clone(),
            answers: Mutex::new(answers.into_iter().collect()),
            asked: AtomicUsize::new(0),
            meanwhile: None,
            recycles: true,
        })
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

impl Authority for System {
    fn reach(&self, change: ProtectedChange<'_>) -> bool {
        if let Some(meanwhile) = &self.meanwhile {
            meanwhile(change);
        }
        // The folder that holds the closed one is the user's.
        if let ProtectedChange::RemoveHolder { item } = change {
            return item == self.closed.root.path();
        }
        let links = cfg!(unix) || !matches!(change, ProtectedChange::AddLink { .. });
        let folder = change.folder().unwrap();
        let Ok(closed) = self.closed.folder().canonicalize() else {
            return false;
        };
        links && folder.canonicalize().unwrap().starts_with(closed)
    }

    fn ask(
        &self,
        _: &Path,
        _: Option<u64>,
        _: &Arc<AtomicBool>,
    ) -> Result<Arc<dyn Administrator>, AdministratorError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let answer = self.answers.lock().unwrap().pop_front();
        answer.expect("asked once more").map(|side| side as _)
    }

    #[cfg(windows)]
    fn recycles(&self) -> bool {
        self.recycles
    }

    #[cfg(windows)]
    fn binned(&self, item: &crate::systems::history_delete::PreparedDelete) -> bool {
        let there = fs::read_dir(self.closed.bin()).unwrap();
        there.flatten().any(|found| item.is_at(&found.path()))
    }
}

struct Files {
    closed: Arc<Closed>,
    mine: tempfile::TempDir,
}

impl Files {
    /// `names` in the user's folder, each holding its name.
    fn new(names: &[&str]) -> Self {
        let mine = tempfile::tempdir().unwrap();
        for name in names {
            fs::write(mine.path().join(name), name).unwrap();
        }
        let closed = Closed::new();
        Self { closed, mine }
    }

    /// As `new`, in the closed folder.
    fn inside(names: &[&str]) -> Self {
        let files = Self::new(&[]);
        files.closed.opened(|| {
            for name in names {
                fs::write(files.closed.folder().join(name), name).unwrap();
            }
        });
        files
    }

    fn mine(&self, name: &str) -> PathBuf {
        self.mine.path().join(name)
    }

    fn there(&self, name: &str) -> PathBuf {
        self.closed.folder().join(name)
    }

    fn brings(&self, kind: FileOpType, names: &[&str], system: &Arc<System>) -> FileOperation {
        let sources = names.iter().map(|name| self.mine(name)).collect();
        self.operation(kind, sources, self.closed.folder(), system)
    }

    fn takes(&self, names: &[&str], system: &Arc<System>) -> FileOperation {
        let sources = names.iter().map(|name| self.there(name)).collect();
        self.operation(FileOpType::Move, sources, self.mine.path().into(), system)
    }

    fn operation(
        &self,
        kind: FileOpType,
        sources: Vec<PathBuf>,
        target: PathBuf,
        system: &Arc<System>,
    ) -> FileOperation {
        let mut operation = FileOperation::new(kind, sources, Some(target), None);
        operation.agreement = Arc::new(Agreement::under(system.clone()));
        operation
    }

    /// Each name of the closed folder with what it holds.
    fn inside_now(&self) -> Vec<(String, String)> {
        let read = |name: String| {
            let held = fs::read(self.there(&name)).unwrap();
            (name, String::from_utf8(held).unwrap())
        };
        self.closed.names().into_iter().map(read).collect()
    }

    fn mine_now(&self) -> Vec<String> {
        let paths = content(self.mine.path()).into_keys();
        paths.map(|path| path.display().to_string()).collect()
    }
}

fn same(names: &[&str]) -> Vec<(String, String)> {
    let same = |name: &&str| (name.to_string(), name.to_string());
    names.iter().map(same).collect()
}

fn last(run: &Run) -> Transaction {
    run.history.get_state().undo_stack.pop().unwrap()
}

fn refused() -> AdministratorError {
    AdministratorError::Refused("a file of the system".into())
}

fn lost() -> AdministratorError {
    AdministratorError::Lost("its process ended".into())
}

#[test]
fn a_copy_continues_as_administrator_asked_once() {
    let names = ["a", "b", "c"];
    let files = Files::new(&names);
    let side = Arc::new(Side::new(&files.closed));
    let system = System::new(&files.closed, [Ok(side.clone())]);
    let run = run(files.brings(FileOpType::Copy, &names, &system), |item| {
        assert!(item.administrator && !item.retry);
        assert_eq!(item.cause, "error_access_denied");
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!((run.names(), system.asked()), (vec!["a".to_string()], 1));
    assert_eq!(files.inside_now(), same(&names));
    assert_eq!(side.changes(), 3);
    assert_eq!(run.operation.processed_bytes, 3);
    let entry = last(&run);
    assert_eq!(entry.reach, HistoryReach::UndoOnly);
    assert_eq!(entry.details.created_files.unwrap().len(), 3);
    // The administrator went with the operation.
    assert!(!run.operation.agreement.granted());
    assert_eq!(Arc::strong_count(&side), 1);
}

#[test]
fn a_file_chooser_keeps_the_users_rights() {
    if everywhere_at_home() {
        return;
    }
    let files = Files::new(&["a", "b"]);
    let system = System::new(&files.closed, []);
    let operation = files.brings(FileOpType::Copy, &["a", "b"], &system);
    let run = run(operation.with_the_users_rights(), |_| Some(AGREES));
    assert!(matches!(run.operation.status, OpStatus::Error(_)));
    assert_eq!((run.asked.len(), system.asked()), (0, 0));
    assert!(files.inside_now().is_empty());
}

#[test]
fn a_folder_goes_with_its_content() {
    let files = Files::new(&["loose"]);
    fs::create_dir_all(files.mine("folder/below")).unwrap();
    for name in ["folder/first", "folder/below/second"] {
        fs::write(files.mine(name), name).unwrap();
    }
    let side = Arc::new(Side::new(&files.closed));
    let system = System::new(&files.closed, [Ok(side)]);
    let operation = files.brings(FileOpType::Copy, &["folder", "loose"], &system);
    let run = run(operation, |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!((run.asked.len(), system.asked()), (1, 1));
    assert_eq!(content(&files.closed.folder()), content(files.mine.path()));
    assert_eq!(last(&run).details.created_dirs.unwrap().len(), 2);
}

#[test]
fn a_refused_agreement_is_asked_again_or_left_out() {
    let files = Files::new(&["a", "b"]);
    let side = Arc::new(Side::new(&files.closed));
    let unavailable = AdministratorError::Unavailable("no agent".into());
    let answers = [
        Err(AdministratorError::Declined),
        Err(unavailable),
        Ok(side),
    ];
    let system = System::new(&files.closed, answers);
    let agreed = run(files.brings(FileOpType::Copy, &["a", "b"], &system), |_| {
        Some(AGREES)
    });
    assert_eq!(agreed.operation.status, OpStatus::Completed);
    assert_eq!(system.asked(), 3);
    let causes: Vec<_> = agreed
        .asked
        .iter()
        .map(|item| item.cause.as_str())
        .collect();
    let unavailable = "Administrator rights are unavailable: no agent";
    assert_eq!(
        causes,
        ["error_access_denied", "error_access_denied", unavailable]
    );

    let files = Files::new(&["a", "b"]);
    let system = System::new(&files.closed, [Err(AdministratorError::Declined)]);
    let mut answers = [AGREES, FailureAnswer::SkipAll].into_iter();
    let left = run(files.brings(FileOpType::Move, &["a", "b"], &system), |_| {
        answers.next()
    });
    assert_eq!(left.left().failed, 2);
    assert_eq!(files.mine_now(), ["a", "b"]);
    assert!(files.closed.names().is_empty());
    // Neither takes its room any more.
    let promises = format!("{:?}", left.operation.promises);
    assert!(promises.contains("begun: 2,"), "{promises}");
}

#[test]
fn a_move_removes_each_source_once_its_copy_is_checked() {
    let names = ["a", "b", "c"];
    let files = Files::new(&names);
    let mine = files.mine.path().to_path_buf();
    // Every source is there as long as copies are being made.
    let side = Side::new(&files.closed).with(move |_| {
        assert_eq!(fs::read_dir(&mine).unwrap().count(), 3);
        None
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let run = run(files.brings(FileOpType::Move, &names, &system), |_| {
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(files.inside_now(), same(&names));
    assert!(files.mine_now().is_empty());
    assert_eq!(last(&run).details.moved_files.unwrap().len(), 3);
}

#[test]
fn a_source_changed_since_the_plan_goes_as_it_is_or_is_asked_about() {
    let names = ["a", "b", "c"];
    let files = Files::new(&names);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.brings(FileOpType::Move, &names, &system), |item| {
        if !item.administrator {
            assert_eq!(files.inside_now().len(), 2);
            return Some(FailureAnswer::Retry);
        }
        fs::write(files.mine("b"), "written").unwrap();
        // Another file under the name.
        fs::write(files.mine("new"), "another").unwrap();
        fs::rename(files.mine("new"), files.mine("c")).unwrap();
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(run.names(), ["a", "c"]);
    let expected = [("a", "a"), ("b", "written"), ("c", "another")];
    let expected = expected.map(|(name, held)| (name.to_string(), held.to_string()));
    assert_eq!(files.inside_now(), expected);
    assert!(files.mine_now().is_empty());
}

/// Windows lets nobody write in a source meanwhile.
#[cfg(unix)]
#[test]
fn a_source_changed_after_its_copy_is_neither_kept_nor_removed() {
    let files = Files::new(&["a", "b"]);
    let path = files.mine("a");
    let side = Side::new(&files.closed).with(move |item| {
        if item.ends_with("b") {
            fs::write(&path, "later").unwrap();
        }
        None
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
    let run = run(files.brings(FileOpType::Move, &["a", "b"], &system), |_| {
        answers.next()
    });
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.inside_now(), same(&["b"]));
    assert_eq!(fs::read(files.mine("a")).unwrap(), b"later");
}

#[test]
fn a_name_taken_meanwhile_stays_and_the_copy_goes() {
    let files = Files::new(&["a", "b"]);
    let side = Side::new(&files.closed);
    *side.rival.lock().unwrap() = Some("a");
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
    let run = run(files.brings(FileOpType::Move, &["a", "b"], &system), |_| {
        answers.next()
    });
    assert_eq!(run.names(), ["a", "a"]);
    assert_eq!(run.left().failed, 1);
    let expected = [("a", "rival"), ("b", "b")];
    let expected = expected.map(|(name, held)| (name.to_string(), held.to_string()));
    assert_eq!(files.inside_now(), expected);
    assert_eq!(files.mine_now(), ["a"]);
}

#[test]
fn an_administrator_that_disappears_in_a_batch_is_asked_for_again() {
    let names = ["a", "b-longer", "c"];
    let files = Files::new(&names);
    let dying = Side::new(&files.closed).with(|item| item.ends_with("b-longer").then(lost));
    let answers = [Ok(Arc::new(dying)), Ok(Arc::new(Side::new(&files.closed)))];
    let system = System::new(&files.closed, answers);
    let mut halves = Vec::new();
    let run = run(files.brings(FileOpType::Move, &names, &system), |item| {
        assert!(item.administrator);
        halves.push(files.inside_now());
        Some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(system.asked(), 2);
    // What was checked before is kept, and the half file is there until the user agrees again.
    let half = vec![("a".into(), "a".into()), ("b-longer".into(), "b-lo".into())];
    assert_eq!(halves, [Vec::new(), half]);
    assert_eq!(files.inside_now(), same(&names));
    assert!(files.mine_now().is_empty());
}

#[test]
fn a_file_refused_even_so_leaves_the_others_go() {
    let names = ["a", "b", "c"];
    let files = Files::new(&names);
    let side = Side::new(&files.closed).with(|item| item.ends_with("b").then(refused));
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut answers = [AGREES, FailureAnswer::Retry, FailureAnswer::Skip].into_iter();
    let run = run(files.brings(FileOpType::Move, &names, &system), |_| {
        answers.next()
    });
    assert_eq!(run.names(), ["a", "b", "b"]);
    assert!(!run.asked[1].administrator && run.asked[1].retry);
    assert_eq!(run.left().failed, 1);
    assert_eq!(system.asked(), 1);
    assert_eq!(files.inside_now(), same(&["a", "c"]));
    assert_eq!(files.mine_now(), ["b"]);
    // Each file of one byte frees its room once.
    let promises = format!("{:?}", run.operation.promises);
    assert!(promises.contains("begun: 3,"), "{promises}");
}

/// A junction of Windows whose name is taken stays in the folder that may not go: an
/// administrator only removes an empty one.
#[cfg(windows)]
#[test]
fn a_folder_kept_by_a_hidden_link_is_asked_about() {
    let files = Files::new(&[]);
    let made = files.mine("made");
    for folder in [&made, &files.mine("folder")] {
        fs::create_dir(folder).unwrap();
        hidden_junction(&folder.join("My Music"), files.mine.path());
    }
    fs::write(made.join("b"), "b").unwrap();
    rights(&made, &["/deny", "*S-1-1-0:(DE)"]);
    files
        .closed
        .opened(|| fs::rename(&made, files.there("folder")).unwrap());
    let link = files.there("folder/My Music");
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let mut operation = files.takes(&["folder"], &system);
    let folder = files.there("folder").to_string_lossy().into_owned();
    operation.resolutions = Some([(folder, ConflictAction::Replace)].into());
    let run = run(operation, |item| match item.administrator {
        true => Some(AGREES),
        false => Some(FailureAnswer::Skip),
    });
    assert_eq!(run.left().names, ["folder"], "{:?}", run.names());
    assert!(!run.asked.last().unwrap().administrator);
    assert!(link.symlink_metadata().is_ok());
    assert_eq!(fs::read(files.mine("folder/b")).unwrap(), b"b");
}

#[test]
fn a_cancellation_in_a_batch_keeps_only_what_was_checked() {
    let names = ["a", "b", "c"];
    let files = Files::new(&names);
    let system = System::new(&files.closed, []);
    let operation = files.brings(FileOpType::Move, &names, &system);
    let cancel = operation.cancel_flag.clone();
    let side = Side::new(&files.closed).with(move |item| {
        item.ends_with("b").then(|| {
            cancel.store(true, Ordering::Relaxed);
            io::Error::from(io::ErrorKind::Interrupted).into()
        })
    });
    system.answers.lock().unwrap().push_back(Ok(Arc::new(side)));
    let run = run(operation, |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert!(files.inside_now().is_empty());
    assert_eq!(files.mine_now(), names);
}

#[test]
fn a_replaced_file_stays_until_the_new_one_is_checked() {
    let replaced = |refuses: bool| {
        let files = Files::new(&["a"]);
        let there = files.there("a");
        files.closed.opened(|| fs::write(&there, "old").unwrap());
        let seen = there.clone();
        let side = Side::new(&files.closed).with(move |item| {
            assert_eq!(fs::read(&seen).unwrap(), b"old");
            let placed = item.ends_with("a");
            if placed {
                let mut beside = fs::read_dir(seen.parent().unwrap()).unwrap();
                let new = beside.find(|it| it.as_ref().unwrap().file_name() != "a");
                assert_eq!(fs::read(new.unwrap().unwrap().path()).unwrap(), b"a");
            }
            (placed && refuses).then(refused)
        });
        let system = System::new(&files.closed, [Ok(Arc::new(side))]);
        let mut operation = files.brings(FileOpType::Copy, &["a"], &system);
        let source = files.mine("a").to_string_lossy().into_owned();
        operation.resolutions = Some([(source, ConflictAction::Replace)].into());
        let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
        let run = run(operation, |_| answers.next());
        (files.inside_now(), run)
    };
    let (inside, run) = replaced(false);
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(inside, same(&["a"]));
    assert!(last(&run).undo_block().is_some());
    let (inside, run) = replaced(true);
    assert_eq!(run.left().failed, 1);
    assert_eq!(inside, [("a".to_string(), "old".to_string())]);
}

#[test]
fn a_copy_that_differs_goes_and_its_source_stays() {
    for replaces in [false, true] {
        let files = Files::new(&["a", "b"]);
        let side = Side::new(&files.closed);
        *side.spoiled.lock().unwrap() = true;
        let system = System::new(&files.closed, [Ok(Arc::new(side))]);
        let mut operation = files.brings(FileOpType::Move, &["a", "b"], &system);
        if replaces {
            let old = || fs::write(files.there("a"), "old").unwrap();
            files.closed.opened(old);
            let source = files.mine("a").to_string_lossy().into_owned();
            operation.resolutions = Some([(source, ConflictAction::Replace)].into());
        }
        let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
        let run = run(operation, |_| answers.next());
        assert_eq!(run.names(), ["a", "a"]);
        assert_eq!(run.left().failed, 1);
        assert_eq!(files.mine_now(), ["a"]);
        assert_eq!(fs::read(files.mine("a")).unwrap(), b"a");
        let mut expected = same(&["b"]);
        if replaces {
            expected.insert(0, ("a".to_string(), "old".to_string()));
        }
        assert_eq!(files.inside_now(), expected);
    }
}

/// What took the name of the file to replace was not agreed upon.
#[cfg(unix)]
#[test]
fn a_link_that_took_the_place_of_a_replaced_file_stays() {
    let files = Files::new(&["a"]);
    let there = files.there("a");
    files.closed.opened(|| fs::write(&there, "old").unwrap());
    let (closed, place) = (files.closed.clone(), there.clone());
    let side = Side::new(&files.closed).with(move |item| {
        if item != place {
            closed.opened(|| {
                fs::remove_file(&place).unwrap();
                std::os::unix::fs::symlink("elsewhere", &place).unwrap();
            });
        }
        None
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut operation = files.brings(FileOpType::Copy, &["a"], &system);
    let source = files.mine("a").to_string_lossy().into_owned();
    operation.resolutions = Some([(source, ConflictAction::Replace)].into());
    let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
    run(operation, |_| answers.next());
    assert_eq!(files.closed.names(), ["a"]);
    assert_eq!(fs::read_link(there).unwrap(), Path::new("elsewhere"));
}

#[test]
fn a_move_out_of_a_closed_folder_asks_for_its_sources() {
    let names = ["a", "b", "c", "d"];
    let files = Files::inside(&names);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let operation = files.takes(&names, &system);
    operation.turbo_flag.store(true, Ordering::Relaxed);
    let run = run(operation, |item| {
        assert!(item.administrator);
        Some(AGREES)
    });
    assert_eq!(
        run.operation.status,
        OpStatus::Completed,
        "{:?}",
        run.names()
    );
    assert_eq!((run.asked.len(), system.asked()), (1, 1));
    assert_eq!(files.mine_now(), names);
    assert!(files.closed.names().is_empty());
}

/// The user went there through a link of their own, which may lead elsewhere meanwhile.
#[test]
fn the_administrator_gets_the_resolved_folders() {
    let files = Files::inside(&[]);
    files.closed.opened(|| {
        fs::create_dir_all(files.there("album/below")).unwrap();
        fs::write(files.there("album/below/a"), "a").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("album", files.there("link")).unwrap();
    });
    let way = files.mine("way");
    #[cfg(windows)]
    crate::platform::windows_reparse_tests::junction(&way, &files.closed.folder());
    #[cfg(unix)]
    std::os::unix::fs::symlink(files.closed.folder(), &way).unwrap();
    let target = files.mine("target");
    fs::create_dir(&target).unwrap();
    let seen = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
    let given = seen.clone();
    let side = Side::new(&files.closed).with(move |path| {
        given.lock().unwrap().push(path.to_path_buf());
        None
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let names: &[&str] = if cfg!(unix) {
        &["album", "link"]
    } else {
        &["album"]
    };
    let sources = names.iter().map(|name| way.join(name)).collect();
    let operation = files.operation(FileOpType::Move, sources, target, &system);
    let run = run(operation, |item| item.administrator.then_some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert!(files.closed.names().is_empty());
    let seen = seen.lock().unwrap();
    for name in names {
        assert!(seen.iter().any(|path| path.ends_with(name)), "{seen:?}");
    }
    assert!(!seen.iter().any(|path| path.starts_with(&way)), "{seen:?}");
}

/// It is planned alone, and the others still wait.
#[test]
fn the_only_file_of_a_folder_that_cannot_move_whole_may_be_left_out() {
    let files = Files::new(&["a"]);
    fs::create_dir(files.mine("folder")).unwrap();
    fs::write(files.mine("folder/b"), "b").unwrap();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let operation = files.brings(FileOpType::Move, &["folder", "a"], &system);
    let run = run(operation, |item| {
        if item.administrator {
            fs::remove_file(files.mine("folder/b")).unwrap();
            return Some(AGREES);
        }
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.names(), ["folder", "b"]);
    assert!(run.asked.iter().all(|item| item.others));
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.closed.names(), ["a", "folder"]);
}

#[test]
fn a_source_that_may_not_go_stays_beside_its_copy() {
    let files = Files::inside(&["a", "b"]);
    let side = Side::new(&files.closed).with(|item| item.ends_with("a").then(refused));
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
    let run = run(files.takes(&["a", "b"], &system), |_| answers.next());
    assert_eq!(run.names(), ["a", "a"]);
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.mine_now(), ["a", "b"]);
    assert_eq!(files.inside_now(), same(&["a"]));
}

/// Its copy went while the user was asked: the source is the only one left.
#[test]
fn a_source_stays_when_its_copy_is_gone() {
    let files = Files::new(&["a", "b"]);
    let closed = files.closed.clone();
    let side = Side::new(&files.closed).with(|item| item.ends_with("b").then(refused));
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut asked = 0;
    let run = run(files.brings(FileOpType::Move, &["a", "b"], &system), |_| {
        asked += 1;
        if asked == 1 {
            return Some(AGREES);
        }
        // The first one completed its move before the question.
        assert_eq!(closed.names(), ["a"]);
        assert_eq!(files.mine_now(), ["b"]);
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.mine_now(), ["b"]);
}

/// Windows lets nobody take away a copy held.
#[cfg(unix)]
#[test]
fn a_source_let_go_with_others_stays_when_its_copy_goes_before_them() {
    let files = Files::inside(&["a", "b"]);
    let (first, second) = (files.mine("a"), files.mine("b"));
    let mut system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    // Both are copied, and the source of the first one was just let go.
    Arc::get_mut(&mut system).unwrap().meanwhile = Some(Box::new(move |change| {
        let last = matches!(change, ProtectedChange::Remove { item } if item.ends_with("b"));
        if last && second.exists() {
            let _ = fs::remove_file(&first);
        }
    }));
    let run = run(files.takes(&["a", "b"], &system), |_| Some(AGREES));
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.inside_now(), same(&["a"]));
    assert_eq!(files.mine_now(), ["b"]);
}

#[test]
fn each_operation_asks_for_itself() {
    let files = Files::new(&["a", "b"]);
    std::thread::scope(|scope| {
        for name in ["a", "b"] {
            let files = &files;
            scope.spawn(move || {
                let side = Ok(Arc::new(Side::new(&files.closed)));
                let system = System::new(&files.closed, [side]);
                let operation = files.brings(FileOpType::Copy, &[name], &system);
                let run = run(operation, |item| {
                    std::thread::sleep(Duration::from_millis(50));
                    item.administrator.then_some(AGREES)
                });
                assert_eq!(run.operation.status, OpStatus::Completed);
                assert_eq!(system.asked(), 1);
            });
        }
    });
    assert_eq!(files.inside_now(), same(&["a", "b"]));
}

#[cfg(unix)]
#[test]
fn links_go_as_links() {
    let files = Files::new(&["a"]);
    std::os::unix::fs::symlink("a", files.mine("link")).unwrap();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let operation = files.brings(FileOpType::Move, &["link", "a"], &system);
    let run = run(operation, |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(system.asked(), 1);
    assert_eq!(fs::read_link(files.there("link")).unwrap(), Path::new("a"));
    assert_eq!(files.closed.names(), ["a", "link"]);
    assert!(files.mine_now().is_empty());
}

/// The side disappears once it has removed an item, before it says so.
#[test]
fn a_source_gone_without_an_answer_is_moved() {
    let names = ["a", "b", "c"];
    let files = Files::inside(&names);
    let dying = Side::new(&files.closed);
    *dying.last.lock().unwrap() = Some("b");
    let answers = [Ok(Arc::new(dying)), Ok(Arc::new(Side::new(&files.closed)))];
    let system = System::new(&files.closed, answers);
    let run = run(files.takes(&names, &system), |item| {
        Some(if item.administrator {
            AGREES
        } else {
            FailureAnswer::Skip
        })
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(run.names(), ["a", "c"]);
    assert_eq!(files.mine_now(), names);
    assert!(files.closed.names().is_empty());
    assert_eq!(last(&run).details.moved_files.unwrap().len(), 3);
}

#[test]
fn a_folder_gone_without_an_answer_is_moved() {
    let files = Files::inside(&[]);
    files.closed.opened(|| {
        fs::create_dir(files.there("folder")).unwrap();
        fs::write(files.there("folder/a"), "a").unwrap();
    });
    let dying = Side::new(&files.closed);
    *dying.last.lock().unwrap() = Some("folder");
    let system = System::new(&files.closed, [Ok(Arc::new(dying))]);
    let run = run(files.takes(&["folder"], &system), |item| {
        item.administrator.then_some(AGREES)
    });
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(system.asked(), 1);
    assert_eq!(fs::read(files.mine("folder/a")).unwrap(), b"a");
    assert!(files.closed.names().is_empty());
    assert_eq!(last(&run).details.moved_dirs.unwrap().len(), 1);
}

#[test]
fn what_an_administrator_left_goes_with_the_next_one() {
    let files = Files::new(&["a-longer", "b"]);
    let dying = Side::new(&files.closed).with(|item| item.ends_with("a-longer").then(lost));
    let answers = [Ok(Arc::new(dying)), Ok(Arc::new(Side::new(&files.closed)))];
    let system = System::new(&files.closed, answers);
    let mut answers = [AGREES, FailureAnswer::Skip, AGREES].into_iter();
    let operation = files.brings(FileOpType::Copy, &["a-longer", "b"], &system);
    let run = run(operation, |_| answers.next());
    assert_eq!(run.names(), ["a-longer", "a-longer", "b"]);
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.inside_now(), same(&["b"]));
}

/// The user made it whole meanwhile: it is theirs.
#[test]
fn what_an_administrator_left_stays_once_written() {
    let files = Files::new(&["a-longer", "b"]);
    let dying = Side::new(&files.closed).with(|item| item.ends_with("a-longer").then(lost));
    let answers = [Ok(Arc::new(dying)), Ok(Arc::new(Side::new(&files.closed)))];
    let system = System::new(&files.closed, answers);
    let operation = files.brings(FileOpType::Copy, &["a-longer", "b"], &system);
    let mut asked = 0;
    let run = run(operation, |_| {
        asked += 1;
        if asked != 2 {
            return Some(AGREES);
        }
        files.closed.append("a-longer", b"nger");
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.left().failed, 1);
    assert_eq!(files.inside_now(), same(&["a-longer", "b"]));
}

/// Another program took the name, and Windows did not say what it called the copy.
#[test]
fn a_copy_without_a_name_is_told_and_nothing_is_removed() {
    let files = Files::new(&["a", "b"]);
    let closed = files.closed.clone();
    let side = Side::new(&files.closed).with(move |item| {
        if !item.ends_with("a") {
            return None;
        }
        closed.opened(|| fs::write(item, "another program's").unwrap());
        Some(AdministratorError::Unnamed(item.display().to_string()))
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let mut answers = [AGREES, FailureAnswer::Skip].into_iter();
    let operation = files.brings(FileOpType::Move, &["a", "b"], &system);
    let run = run(operation, |_| answers.next());
    assert_eq!(run.names(), ["a", "a"]);
    let told = AdministratorError::from_message(&run.asked[1].cause);
    assert!(matches!(told, Some(AdministratorError::Unnamed(path)) if path.ends_with('a')));
    assert_eq!(files.mine_now(), ["a"]);
    assert_eq!(fs::read(files.there("a")).unwrap(), b"another program's");
    assert_eq!(fs::read(files.there("b")).unwrap(), b"b");
}

#[cfg(unix)]
mod unix {
    use super::*;

    fn set_mode(folder: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Gives `folder` its rights back after a while, for a move that would try for ever.
    fn opened_later(folder: PathBuf) {
        std::thread::spawn(move || {
            use std::os::unix::fs::PermissionsExt;
            std::thread::sleep(Duration::from_secs(1));
            // Gone already when the move did not wait for it.
            let _ = fs::set_permissions(&folder, fs::Permissions::from_mode(0o755));
        });
    }

    #[test]
    fn a_link_that_cannot_be_checked_is_asked_about() {
        if everywhere_at_home() {
            return;
        }
        let files = Files::new(&[]);
        std::os::unix::fs::symlink("a", files.mine("link")).unwrap();
        let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
        let operation = files.brings(FileOpType::Move, &["link"], &system);
        let folder = files.mine.path().to_path_buf();
        let run = run(operation, |item| {
            if item.administrator {
                set_mode(&folder, 0);
                opened_later(folder.clone());
                return Some(AGREES);
            }
            set_mode(&folder, 0o755);
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.names(), ["link", "link"]);
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert_eq!(files.closed.names(), ["link"]);
    }

    #[test]
    fn a_link_to_remove_that_cannot_be_checked_is_asked_about() {
        if everywhere_at_home() {
            return;
        }
        let files = Files::inside(&[]);
        let link = files.there("link");
        files
            .closed
            .opened(|| std::os::unix::fs::symlink("a", &link).unwrap());
        let mut system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
        let (folder, copy) = (files.closed.folder(), files.mine("link"));
        let once = AtomicBool::new(true);
        Arc::get_mut(&mut system).unwrap().meanwhile = Some(Box::new(move |_| {
            if copy.is_symlink() && once.swap(false, Ordering::Relaxed) {
                set_mode(&folder, 0);
                opened_later(folder.clone());
            }
        }));
        let folder = files.closed.folder();
        let run = run(files.takes(&["link"], &system), |item| {
            if item.administrator {
                return Some(AGREES);
            }
            set_mode(&folder, 0o555);
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.names(), ["link", "link"]);
        assert_eq!(run.asked[1].step, FailedStep::Removal);
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert!(files.closed.names().is_empty());
    }

    #[test]
    fn a_cancellation_leaves_the_link_not_yet_removed() {
        let files = Files::inside(&[]);
        files
            .closed
            .opened(|| std::os::unix::fs::symlink("a", files.there("link")).unwrap());
        let mut system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
        let (copy, cancel) = (files.mine("link"), Arc::new(AtomicBool::new(false)));
        let cancelled = cancel.clone();
        Arc::get_mut(&mut system).unwrap().meanwhile = Some(Box::new(move |_| {
            cancelled.fetch_or(copy.is_symlink(), Ordering::Relaxed);
        }));
        let mut operation = files.takes(&["link"], &system);
        operation.cancel_flag = cancel;
        let run = run(operation, |_| Some(AGREES));
        assert_eq!(run.operation.status, OpStatus::Cancelled);
        assert_eq!(files.closed.names(), ["link"]);
        // Undo has the one beside it to remove.
        assert_eq!(last(&run).details.created_links.unwrap().len(), 1);
    }

    #[test]
    fn a_link_gone_without_an_answer_is_moved() {
        let files = Files::inside(&[]);
        files
            .closed
            .opened(|| std::os::unix::fs::symlink("a", files.there("link")).unwrap());
        let dying = Side::new(&files.closed);
        *dying.last.lock().unwrap() = Some("link");
        let system = System::new(&files.closed, [Ok(Arc::new(dying))]);
        let run = run(files.takes(&["link"], &system), |item| {
            item.administrator.then_some(AGREES)
        });
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert_eq!(files.mine_now(), ["link"]);
        assert_eq!(last(&run).details.moved_links.unwrap().len(), 1);
    }

    /// Its copy belongs to the administrator, and the user may not look into it any more.
    #[test]
    fn a_private_folder_put_there_has_no_undo() {
        use crate::models::transaction::UndoBlock;
        if everywhere_at_home() {
            return;
        }
        for (mode, block) in [(0o700, Some(UndoBlock::Closed)), (0o755, None)] {
            let files = Files::new(&[]);
            fs::create_dir(files.mine("folder")).unwrap();
            fs::write(files.mine("folder/a"), "a").unwrap();
            set_mode(&files.mine("folder"), mode);
            let side = Arc::new(Side::new(&files.closed));
            let system = System::new(&files.closed, [Ok(side)]);
            let operation = files.brings(FileOpType::Move, &["folder"], &system);
            let run = run(operation, |_| Some(AGREES));
            assert_eq!(run.operation.status, OpStatus::Completed);
            assert_eq!(last(&run).undo_block(), block);
            assert_eq!(run.history.summary().undo_blocked, block);
            files.closed.set(false);
            set_mode(&files.there("folder"), 0o755);
            assert_eq!(fs::read(files.there("folder/a")).unwrap(), b"a");
        }
    }
}
