//! Real files that cannot be read, answered about as the interface does.
use super::*;
use crate::models::error::FilesNotGiven;
use crate::models::HistoryManager;
use crate::systems::file_ops::{FileOpType, FileOperationManager, ItemOutcome, OpStatus};
use std::collections::BTreeMap;
#[cfg(windows)]
use std::collections::HashMap;
use std::fs;
use std::time::Duration;

#[path = "failures/administered.rs"]
mod administered;
#[path = "failures/full_volume.rs"]
mod full_volume;
#[path = "failures/kept_both.rs"]
mod kept_both;
#[path = "failures/removals.rs"]
mod removals;

/// Keeps a file, or the content of a folder, from being read until it is dropped.
struct Refused {
    #[cfg(unix)]
    path: PathBuf,
    #[cfg(windows)]
    _open: fs::File,
}

impl Refused {
    /// Another program holds the file.
    #[cfg(windows)]
    fn file(path: &Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::File::options().read(true).share_mode(0).open(path);
        Self {
            _open: open.unwrap(),
        }
    }

    #[cfg(unix)]
    fn file(path: &Path) -> Self {
        set_mode(path, 0);
        Self { path: path.into() }
    }
}

#[cfg(unix)]
impl Drop for Refused {
    fn drop(&mut self) {
        set_mode(&self.path, 0o755);
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A junction as Windows keeps for old programs.
#[cfg(windows)]
fn hidden_junction(link: &Path, leads: &Path) {
    crate::platform::windows_reparse_tests::junction(link, leads);
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(link, 0x2 | 0x4)
        .unwrap();
}

/// Changes the rights of an item, a link itself.
#[cfg(windows)]
fn rights(path: &Path, change: &[&str]) {
    let mut icacls = std::process::Command::new("icacls");
    icacls.arg(path).args(change).arg("/L");
    assert!(icacls.output().unwrap().status.success());
}

/// Root reads everything.
fn reads_all() -> bool {
    #[cfg(unix)]
    return rustix::process::geteuid().is_root();
    #[cfg(not(unix))]
    false
}

struct Run {
    operation: FileOperation,
    asked: Vec<FailedItem>,
    history: Arc<HistoryManager>,
}

impl Run {
    fn left(&self) -> FilesNotGiven {
        match &self.operation.status {
            OpStatus::Error(message) => FilesNotGiven::from_message(message).expect(message),
            status => panic!("{status:?}"),
        }
    }

    /// The names asked about, below the folder of the sources.
    fn names(&self) -> Vec<String> {
        let name = |item: &FailedItem| item.source.file_name().unwrap().to_owned();
        let names = self.asked.iter().map(name);
        names.map(|name| name.into_string().unwrap()).collect()
    }
}

/// Runs `operation`, `answer` standing for the user. None cancels.
fn run(operation: FileOperation, answer: impl FnMut(&FailedItem) -> Option<FailureAnswer>) -> Run {
    let history = Arc::new(HistoryManager::new());
    let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
    let work =
        || {
            tokio::runtime::Runtime::new().unwrap().block_on(
                FileOperationManager::execute_operation(history.clone(), operation.clone()),
            );
        };
    let ((), asked) = answering(&operation, work, answer);
    let operation = operation.lock().unwrap().clone();
    Run {
        operation,
        asked,
        history,
    }
}

/// Does `work` for `operation`, `answer` standing for the user.
fn answering<T: Send>(
    operation: &Arc<Mutex<FileOperation>>,
    work: impl FnOnce() -> T + Send,
    mut answer: impl FnMut(&FailedItem) -> Option<FailureAnswer>,
) -> (T, Vec<FailedItem>) {
    let questions = operation.lock().unwrap().questions.clone();
    std::thread::scope(|scope| {
        let mut asked = Vec::new();
        let work = scope.spawn(work);
        while !work.is_finished() {
            let known = asked.last().map_or(0, |item: &FailedItem| item.question);
            if let Some(item) = questions.shown().filter(|item| item.question != known) {
                match answer(&item) {
                    Some(answer) => assert!(questions.answer(item.question, answer)),
                    None => operation
                        .lock()
                        .unwrap()
                        .cancel_flag
                        .store(true, Ordering::Relaxed),
                }
                asked.push(item);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        (work.join().unwrap(), asked)
    })
}

/// Every file below `root` with its content, folders with none.
fn content(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.path() != root)
        .map(|entry| {
            let file = entry.file_type().is_file();
            (
                entry.path().strip_prefix(root).unwrap().to_path_buf(),
                file.then(|| fs::read(entry.path()).unwrap_or_default()),
            )
        })
        .collect()
}

/// `album`: ten photos, an empty folder and `sub` with two more, and a target.
struct Album {
    root: tempfile::TempDir,
    target: tempfile::TempDir,
}

impl Album {
    fn new(target: tempfile::TempDir) -> Self {
        let root = tempfile::tempdir().unwrap();
        let album = root.path().join("album");
        fs::create_dir_all(album.join("sub")).unwrap();
        fs::create_dir(album.join("empty")).unwrap();
        for number in 0..10 {
            fs::write(album.join(format!("{number}.jpg")), [number; 5000]).unwrap();
        }
        fs::write(album.join("sub/a.jpg"), "a").unwrap();
        fs::write(album.join("sub/b.jpg"), "b").unwrap();
        Self { root, target }
    }

    fn here() -> Self {
        Self::new(tempfile::tempdir().unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join("album").join(name)
    }

    fn copied(&self, name: &str) -> PathBuf {
        self.target.path().join("album").join(name)
    }

    fn operation(&self, kind: FileOpType) -> FileOperation {
        let sources = vec![self.root.path().join("album")];
        FileOperation::new(kind, sources, Some(self.target.path().into()), None)
    }
}

fn undo(run: &Run) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime
        .block_on(crate::commands::ops::undo_last_action(&run.history))
        .unwrap();
}

fn redo(run: &Run) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime
        .block_on(crate::commands::ops::redo_last_action(&run.history))
        .unwrap();
}

#[test]
fn a_file_skipped_leaves_the_rest_of_the_copy() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    let mut expected = content(&album.root.path().join("album"));
    expected.remove(Path::new("4.jpg"));
    let refused = Refused::file(&album.path("4.jpg"));
    let run = run(album.operation(FileOpType::Copy), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.names(), ["4.jpg"]);
    let asked = &run.asked[0];
    assert_eq!((asked.step, asked.others), (FailedStep::Copy, true));
    assert!(asked
        .destination
        .ends_with(Path::new("album").join("4.jpg")));
    assert!(asked.cause.contains("(os error "), "{}", asked.cause);
    let left = run.left();
    assert_eq!((left.failed, left.total, left.skipped), (1, 12, true));
    assert_eq!(
        left.names,
        [Path::new("album").join("4.jpg").to_string_lossy()]
    );
    assert_eq!(content(&album.target.path().join("album")), expected);
    let operation = &run.operation;
    assert_eq!((operation.processed_files, operation.total_files), (11, 12));
    assert_eq!(operation.processed_bytes, 45_002);
    assert_eq!(operation.total_bytes, 45_002);
    assert_eq!(operation.item_states(), [ItemOutcome::Partial]);

    // Undo and Redo only know what was done.
    undo(&run);
    assert!(!album.target.path().join("album").exists());
    redo(&run);
    assert_eq!(content(&album.target.path().join("album")), expected);
    drop(refused);

    // The notice's Retry then brings the one that is missing.
    let retry = operation.left_out_retry().unwrap();
    assert_eq!(retry.sources, [album.path("4.jpg")]);
    let retry = super::tests::run(retry, |_| panic!("nothing fails"));
    assert_eq!(retry.operation.status, OpStatus::Completed);
    assert_eq!(fs::read(album.copied("4.jpg")).unwrap(), [4; 5000]);
}

/// Neither a file that cannot be read nor those of a folder that is refused.
#[test]
fn what_is_left_out_before_it_is_begun_takes_no_room() {
    use super::super::{promises::Promises, space::pretended};
    const MIB: usize = 1 << 20;
    if reads_all() {
        return;
    }
    let album = Album::here();
    for name in ["4.jpg", "5.jpg", "sub/a.jpg"] {
        fs::write(album.path(name), vec![1; MIB]).unwrap();
    }
    // Merged, with a file where a folder is to be.
    fs::create_dir(album.target.path().join("album")).unwrap();
    fs::write(album.copied("sub"), "taken").unwrap();
    for (folder, volume) in [(&album.root, 6_012), (&album.target, 6_011)] {
        let space = crate::platform::VolumeSpace {
            free: 10 * MIB as u64,
            volume,
            compresses: false,
            shares_blocks: false,
            keeps_holes: false,
        };
        pretended::tell(folder.path(), Some(space));
    }
    let manager = FileOperationManager::new();
    let mut operation = album.operation(FileOpType::Copy);
    operation.promises.queued_in(&manager.operations);
    let source = album.root.path().join("album").to_string_lossy().into();
    operation.resolutions = Some([(source, crate::models::ConflictAction::Replace)].into());
    let refused = Refused::file(&album.path("4.jpg"));
    let run = run(operation, |_| Some(FailureAnswer::Skip));
    drop(refused);
    assert_eq!(run.names(), ["sub", "4.jpg"]);
    let mut operation = run.operation;
    assert!(format!("{:?}", operation.promises).contains("6011: 3"));
    // As another transfer sees it, while its last file is being written.
    operation.status = OpStatus::Running;
    let first = Arc::new(Mutex::new(operation));
    let other = Arc::new(Mutex::new(album.operation(FileOpType::Copy)));
    other
        .lock()
        .unwrap()
        .promises
        .queued_in(&manager.operations);
    let mut operations = manager.operations.lock().unwrap();
    operations.insert("first".into(), first);
    drop(operations);
    assert_eq!(Promises::of_others(&other, 6_011), 0);
}

/// Tried again, then left out as it cannot be opened any more.
#[test]
fn a_file_begun_twice_frees_its_room_once() {
    use super::super::space::pretended;
    if reads_all() {
        return;
    }
    let album = Album::here();
    for (folder, volume) in [(&album.root, 6_022), (&album.target, 6_021)] {
        let space = crate::platform::VolumeSpace {
            free: 1 << 20,
            volume,
            compresses: false,
            shares_blocks: false,
            keeps_holes: false,
        };
        pretended::tell(folder.path(), Some(space));
    }
    fs::write(album.path("4.jpg"), [4; 6000]).unwrap();
    pretended::fill(album.target.path(), 5000);
    let manager = FileOperationManager::new();
    let mut operation = album.operation(FileOpType::Copy);
    operation.promises.queued_in(&manager.operations);
    let mut refused = None;
    let run = run(operation, |_| {
        if refused.is_some() {
            return Some(FailureAnswer::Skip);
        }
        refused = Some(Refused::file(&album.path("4.jpg")));
        Some(FailureAnswer::Retry)
    });
    drop(refused);
    assert_eq!(run.names(), ["4.jpg", "4.jpg"]);
    // Nine photos of 5000 bytes, the one left out, and two of one byte.
    let promises = format!("{:?}", run.operation.promises);
    assert!(promises.contains("begun: 51002"), "{promises}");
}

/// Something that is neither a file, a folder nor a link.
#[cfg(unix)]
fn special_item(path: &Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// A socket.
#[cfg(windows)]
fn special_item(path: &Path) {
    let parents = crate::systems::path_parents::HeldParents::new(path).unwrap();
    let socket = crate::platform::LinkTarget::new(vec![0x23, 0, 0, 0x80, 0, 0, 0, 0], 0);
    platform()
        .create_link(parents.directory(), path, &socket, false)
        .unwrap();
}

#[test]
fn a_special_item_is_skipped_and_stays_with_its_folder() {
    let Some(target) = elsewhere() else {
        return;
    };
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let album = Album::here();
        let target = tempfile::tempdir_in(target.path()).unwrap();
        // Item by item, even on the same volume.
        fs::create_dir(target.path().join("album")).unwrap();
        let before = content(&album.root.path().join("album"));
        let special = album.path("sub/special");
        special_item(&special);
        let sources = vec![album.root.path().join("album")];
        let answers = [(
            sources[0].to_string_lossy().into(),
            crate::models::ConflictAction::Replace,
        )];
        let operation = FileOperation::new(
            kind.clone(),
            sources,
            Some(target.path().into()),
            Some(answers.into()),
        );
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        assert_eq!(run.names(), ["special"], "{kind:?}");
        let asked = &run.asked[0];
        assert_eq!((asked.others, asked.retry), (true, false));
        assert!(SourceSelectionFailure::special_path(&asked.cause).is_some());
        assert_eq!((run.left().failed, run.left().total), (1, 13));
        assert_eq!(content(&target.path().join("album")), before);
        assert!(special.symlink_metadata().is_ok());
        assert!(run.operation.left_out_retry().is_none());
        if kind == FileOpType::Move {
            let kept: Vec<_> = content(album.root.path()).into_keys().collect();
            let sub = Path::new("album").join("sub");
            assert_eq!(kept, [sub.parent().unwrap(), &sub, &sub.join("special")]);
        }
        undo(&run);
        assert!(content(&target.path().join("album")).is_empty());
        let mut whole = content(&album.root.path().join("album"));
        whole.remove(Path::new("sub/special"));
        assert_eq!(whole, before);
    }
}

#[test]
fn a_file_never_takes_the_place_of_a_folder_nor_of_a_link() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let album = Album::here();
        let target = album.target.path();
        fs::create_dir(target.join("0.jpg")).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        crate::platform::windows_reparse_tests::junction(&target.join("1.jpg"), elsewhere.path());
        #[cfg(unix)]
        std::os::unix::fs::symlink(elsewhere.path(), target.join("1.jpg")).unwrap();
        let sources = ["0.jpg", "1.jpg", "2.jpg"].map(|name| album.path(name));
        let answers = sources
            .iter()
            .map(|source| {
                (
                    source.to_string_lossy().into(),
                    crate::models::ConflictAction::Replace,
                )
            })
            .collect();
        let operation = FileOperation::new(
            kind.clone(),
            sources.to_vec(),
            Some(target.into()),
            Some(answers),
        );
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        assert_eq!(run.names(), ["0.jpg", "1.jpg"], "{kind:?}");
        for asked in &run.asked {
            let expected = crate::models::error::COPY_TARGET_NOT_REPLACEABLE;
            assert!(asked.cause.contains(expected), "{kind:?}: {}", asked.cause);
        }
        assert!(target.join("0.jpg").is_dir() && sources[0].exists());
        assert!(fs::read_link(target.join("1.jpg")).is_ok() && sources[1].exists());
        assert_eq!(fs::read(target.join("2.jpg")).unwrap(), [2; 5000]);
    }
}

/// Without the driver that gives its content, nothing can be read of such a file.
#[cfg(windows)]
#[test]
fn a_file_whose_driver_is_missing_is_skipped_and_stays() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let album = Album::here();
        fs::create_dir(album.target.path().join("album")).unwrap();
        let file = album.path("sub/kept elsewhere");
        let parents = crate::systems::path_parents::HeldParents::new(&file).unwrap();
        // Hierarchical storage, which no Windows still installs.
        let tag = crate::platform::LinkTarget::new(vec![6, 0, 0, 0x80, 0, 0, 0, 0], 0);
        platform()
            .create_link(parents.directory(), &file, &tag, false)
            .unwrap();
        drop(parents);
        let sources = vec![album.root.path().join("album")];
        let answers = [(
            sources[0].to_string_lossy().into(),
            crate::models::ConflictAction::Replace,
        )];
        let target = Some(album.target.path().into());
        let operation = FileOperation::new(kind.clone(), sources, target, Some(answers.into()));
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        assert_eq!(run.names(), ["kept elsewhere"], "{kind:?}");
        let asked = &run.asked[0];
        assert!(!asked.retry && SourceSelectionFailure::special_path(&asked.cause).is_some());
        assert!(file.symlink_metadata().is_ok());
        assert!(!album.copied("sub/kept elsewhere").exists());
        assert_eq!(fs::read(album.copied("sub/a.jpg")).unwrap(), b"a");
    }
}

#[test]
fn a_special_item_alone_is_refused_without_a_question() {
    let album = Album::here();
    special_item(&album.path("special"));
    let sources = vec![album.path("special")];
    let target = Some(album.target.path().to_path_buf());
    let operation = FileOperation::new(FileOpType::Copy, sources, target, None);
    let run = run(operation, |_| panic!("nothing else to go on with"));
    let OpStatus::Error(message) = &run.operation.status else {
        panic!("{:?}", run.operation.status);
    };
    assert!(SourceSelectionFailure::special_path(message).is_some());
    assert!(content(album.target.path()).is_empty());
}

#[test]
fn skipping_all_asks_once_and_a_retry_brings_the_file() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    let mut refused: BTreeMap<_, _> = ["1.jpg", "5.jpg", "8.jpg", "sub/a.jpg"]
        .map(|name| (album.path(name), Refused::file(&album.path(name))))
        .into();
    let mut operation = album.operation(FileOpType::Copy);
    operation.set_turbo(true);
    let mut first = None;
    let run = run(operation, |item| {
        if first.is_some() {
            return Some(FailureAnswer::SkipAll);
        }
        // Closed by its program, then tried again.
        first = refused.remove(&item.source).map(|_| item.source.clone());
        Some(FailureAnswer::Retry)
    });
    assert_eq!(run.asked.len(), 2, "{:?}", run.names());
    assert_eq!(run.left().failed, 3);
    let first = first.unwrap();
    let brought = first.strip_prefix(album.root.path()).unwrap();
    assert!(album.target.path().join(brought).exists());
    for path in refused.keys() {
        let missing = path.strip_prefix(album.root.path()).unwrap();
        assert!(!album.target.path().join(missing).exists());
    }
    assert_eq!(run.operation.processed_files, 9);
}

#[test]
fn a_cancelled_question_ends_the_copy() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    let _refused = Refused::file(&album.path("4.jpg"));
    let run = run(album.operation(FileOpType::Copy), |_| None);
    assert_eq!(run.operation.status, OpStatus::Cancelled);
    assert_eq!(run.asked.len(), 1);
    assert!(!album.copied("4.jpg").exists());
    assert!(run.operation.left_out_retry().is_none());
}

#[test]
fn a_file_alone_is_not_skipped() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    let _refused = Refused::file(&album.path("4.jpg"));
    let sources = vec![album.path("4.jpg")];
    let target = Some(album.target.path().to_path_buf());
    let operation = FileOperation::new(FileOpType::Copy, sources, target, None);
    let run = run(operation, |_| None);
    assert!(!run.asked[0].others);
}

/// A volume other than that of the temporary folder: `OXYDE_TEST_SECOND_VOLUME`, such as
/// another Btrfs subvolume, whose copies share the blocks of their sources.
#[cfg(unix)]
fn elsewhere() -> Option<tempfile::TempDir> {
    let volume = std::env::var_os("OXYDE_TEST_SECOND_VOLUME");
    on_volume(Path::new(&volume.unwrap_or("/dev/shm".into())))
}

#[cfg(unix)]
fn on_volume(root: &Path) -> Option<tempfile::TempDir> {
    use std::os::unix::fs::MetadataExt;
    let target = tempfile::tempdir_in(root).ok()?;
    let volume = |path: &Path| fs::metadata(path).unwrap().dev();
    (volume(target.path()) != volume(&std::env::temp_dir())).then_some(target)
}

/// The drives a test writes to are those of the temporary folder: there, a file in use keeps
/// its folder from being renamed whole.
#[cfg(windows)]
fn elsewhere() -> Option<tempfile::TempDir> {
    tempfile::tempdir().ok()
}

#[test]
fn a_file_skipped_by_a_move_stays_with_its_folders() {
    let Some(target) = elsewhere().filter(|_| !reads_all()) else {
        return;
    };
    let album = Album::new(target);
    let before = content(&album.root.path().join("album"));
    let refused = Refused::file(&album.path("sub/a.jpg"));
    let run = run(album.operation(FileOpType::Move), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(run.names(), ["a.jpg"]);
    assert_eq!(run.asked[0].step, FailedStep::Move);
    assert_eq!(run.left().failed, 1);
    drop(refused);
    let kept: Vec<_> = content(album.root.path()).into_keys().collect();
    let sub = Path::new("album").join("sub");
    assert_eq!(
        kept,
        [PathBuf::from("album"), sub.clone(), sub.join("a.jpg")]
    );
    let mut moved = before.clone();
    moved.remove(&Path::new("sub").join("a.jpg"));
    assert_eq!(content(&album.target.path().join("album")), moved);

    undo(&run);
    assert_eq!(content(&album.root.path().join("album")), before);
    assert!(content(album.target.path()).is_empty());
    redo(&run);
    assert_eq!(content(&album.target.path().join("album")), moved);
    assert_eq!(content(album.root.path()).len(), 3);

    let retry = super::tests::run(run.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(retry.operation.status, OpStatus::Completed);
    assert_eq!(content(&album.target.path().join("album")), before);
    assert!(content(album.root.path()).is_empty());
}

/// Hidden system links to folders, as `My Music` in Documents.
#[cfg(windows)]
#[test]
fn a_retry_ends_the_folder_that_only_kept_such_links() {
    use crate::models::ConflictAction;
    use crate::platform::{platform, windows_reparse_tests::junction, LinkTarget};
    let root = tempfile::tempdir().unwrap();
    let (source, target) = (root.path().join("album"), root.path().join("target"));
    fs::create_dir_all(target.join("album")).unwrap();
    fs::create_dir(&source).unwrap();
    fs::write(source.join("a.jpg"), "a").unwrap();
    fs::write(target.join("album/My Music"), "there before").unwrap();
    junction(&source.join("plain"), root.path());
    let held = crate::systems::path_parents::HeldParents::new(&source.join("plain")).unwrap();
    let folder = held.directory();
    let plain = platform().track_source_item(folder, &source.join("plain"));
    let plain = plain.unwrap();
    let data = platform().source_link_target(&plain, &plain.metadata().unwrap());
    let hidden = LinkTarget::new(data.unwrap().unwrap().data().to_vec(), 0x16);
    let created = platform().create_link(folder, &source.join("My Music"), &hidden, false);
    drop((created.unwrap(), plain, held));
    fs::remove_dir(source.join("plain")).unwrap();

    let refused = Refused::file(&source.join("a.jpg"));
    let merged = HashMap::from([(source.to_string_lossy().into(), ConflictAction::Replace)]);
    let sources = vec![source.clone()];
    let operation = FileOperation::new(
        FileOpType::Move,
        sources,
        Some(target.clone()),
        Some(merged),
    );
    let alone = run(operation, |_| Some(FailureAnswer::Skip));
    drop(refused);
    assert_eq!(alone.left().failed, 1);
    assert!(source.join("My Music").symlink_metadata().is_ok());
    let retry = super::tests::run(alone.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(retry.operation.status, OpStatus::Completed);
    assert!(!source.exists());
    assert_eq!(
        fs::read(target.join("album/My Music")).unwrap(),
        b"there before"
    );
    assert_eq!(fs::read(target.join("album/a.jpg")).unwrap(), b"a");
}

#[test]
fn a_retry_takes_the_file_saved_by_replacement_meanwhile() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let album = Album::new(target);
        let source = album.path("4.jpg");
        let mut refused = Some(Refused::file(&source));
        let run = run(album.operation(kind.clone()), |_| {
            refused = None;
            // As Office saves: a new file takes the name.
            let saved = album.root.path().join("saved");
            fs::write(&saved, "saved since").unwrap();
            fs::rename(saved, &source).unwrap();
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.names(), ["4.jpg"], "{kind:?}");
        let operation = &run.operation;
        assert_eq!(operation.status, OpStatus::Completed, "{kind:?}");
        assert_eq!(fs::read(album.copied("4.jpg")).unwrap(), b"saved since");
        assert_eq!(operation.processed_files, 12);
        assert_eq!(operation.processed_bytes, operation.total_bytes);
        assert_eq!(source.exists(), kind == FileOpType::Copy);
    }
}

#[test]
fn a_whole_disk_or_destination_that_fails_is_not_asked_about() {
    for kind in [
        ErrorKind::Interrupted,
        ErrorKind::StorageFull,
        ErrorKind::QuotaExceeded,
        ErrorKind::ReadOnlyFilesystem,
        ErrorKind::NotConnected,
        ErrorKind::NetworkDown,
    ] {
        assert!(ends_transfer(kind, None), "{kind:?}");
    }
    let unplugged = if cfg!(windows) { 1167 } else { 19 };
    let error = io::Error::from_raw_os_error(unplugged);
    let wrapped = io::Error::new(error.kind(), format!("Reading: {error}"));
    let text = wrapped.to_string();
    assert_eq!(code(&wrapped, &text), Some(unplugged));
    assert!(ends_transfer(wrapped.kind(), code(&wrapped, &text)));
    // In use, a bad sector, a refused name.
    let one = if cfg!(windows) {
        [32, 1117, 123]
    } else {
        [13, 5, 22]
    };
    for one in one.map(io::Error::from_raw_os_error) {
        let text = one.to_string();
        assert!(!ends_transfer(one.kind(), code(&one, &text)), "{one}");
    }
}

#[test]
fn a_target_that_went_away_ends_the_transfer() {
    let album = Album::here();
    let operation = Arc::new(Mutex::new(album.operation(FileOpType::Copy)));
    let folder = fs::File::open(album.root.path());
    // Windows opens no folder this way, and asks nothing of it here.
    let Ok(folder) = folder else { return };
    let failures = Failures::new(&operation, album.target.path(), Some(&folder), Asked::All);
    let bad_sector = || io::Error::from_raw_os_error(5);
    let source = album.path("4.jpg");
    assert!(!failures.concerns_all(&bad_sector(), &source, true));
    let away = album.target.path().with_extension("away");
    fs::rename(album.target.path(), &away).unwrap();
    assert!(failures.concerns_all(&bad_sector(), &source, true));
    fs::rename(&away, album.target.path()).unwrap();
}

#[cfg(unix)]
mod unix {
    use super::*;

    /// Gives every folder back its permissions so the temporary tree can be removed.
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = std::process::Command::new("chmod")
                .args(["-R", "u+rwx"])
                .arg(&self.0)
                .status();
        }
    }

    #[test]
    fn a_refused_name_is_told_from_another_invalid_argument() {
        let invalid = io::Error::from_raw_os_error(22);
        let refused = |name: &str, reading| {
            refused_name(&invalid, &Path::new("/target").join(name), reading).is_some()
        };
        for name in ["a:b", "what?.txt", "dot.", "\u{e9}t\u{e9}"] {
            assert!(refused(name, false), "{name}");
            assert!(!refused(name, true), "{name}");
        }
        assert!(!refused("plain name (2).txt", false));
        let missing = io::Error::from_raw_os_error(2);
        assert_eq!(refused_name(&missing, Path::new("/a:b"), false), None);
    }

    #[test]
    fn a_folder_that_cannot_be_listed_is_one_item() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        for kind in [FileOpType::Copy, FileOpType::Move] {
            let target = tempfile::tempdir_in(target.path()).unwrap();
            let album = Album::new(target);
            fs::create_dir(album.path("sub/empty too")).unwrap();
            let before = content(&album.root.path().join("album"));
            let _restore = Restore(album.root.path().into());
            set_mode(&album.path("sub"), 0);
            let run = run(album.operation(kind.clone()), |_| Some(FailureAnswer::Skip));
            assert_eq!(run.names(), ["sub"], "{kind:?}");
            let left = run.left();
            assert_eq!((left.failed, left.total), (1, 11));
            assert_eq!(left.names, ["album/sub"]);
            assert!(!album.copied("sub").exists());
            assert_eq!(run.operation.processed_files, 10);
            set_mode(&album.path("sub"), 0o755);
            if kind == FileOpType::Move {
                let kept = content(&album.root.path().join("album"));
                assert_eq!(kept.len(), 4, "{kept:?}");
            }
            undo(&run);
            assert_eq!(content(&album.root.path().join("album")), before);
            assert!(content(album.target.path()).is_empty());
            redo(&run);

            let retry = super::run(run.operation.left_out_retry().unwrap(), |_| None);
            assert_eq!(retry.operation.status, OpStatus::Completed);
            assert_eq!(content(&album.target.path().join("album")), before);
            assert_eq!(
                album.path("").exists(),
                kind == FileOpType::Copy,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_folder_opened_again_is_listed_by_a_retry() {
        if reads_all() {
            return;
        }
        let album = Album::here();
        let before = content(&album.root.path().join("album"));
        let _restore = Restore(album.root.path().into());
        set_mode(&album.path("sub"), 0);
        let run = run(album.operation(FileOpType::Copy), |item| {
            set_mode(&item.source, 0o755);
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert_eq!(run.asked.len(), 1);
        assert_eq!(content(&album.target.path().join("album")), before);
    }

    #[test]
    fn a_target_that_refuses_writes_ends_the_transfer() {
        if reads_all() {
            return;
        }
        let album = Album::here();
        let _restore = Restore(album.target.path().into());
        set_mode(album.target.path(), 0o555);
        let run = run(album.operation(FileOpType::Copy), |item| panic!("{item:?}"));
        assert!(matches!(run.operation.status, OpStatus::Error(_)));
    }

    #[test]
    fn a_folder_the_target_refuses_takes_its_content_along() {
        if reads_all() {
            return;
        }
        let album = Album::here();
        let _restore = Restore(album.target.path().into());
        fs::create_dir(album.target.path().join("album")).unwrap();
        fs::write(album.copied("0.jpg"), "kept").unwrap();
        set_mode(&album.target.path().join("album"), 0o555);
        let other = album.root.path().join("other.txt");
        fs::write(&other, "other").unwrap();
        let mut operation = album.operation(FileOpType::Copy);
        let sources = vec![album.root.path().join("album"), other];
        operation = FileOperation::new(
            FileOpType::Copy,
            sources,
            operation.destination.take(),
            None,
        );
        let mut answers = 0;
        let run = run(operation, |_| {
            answers += 1;
            // Its two folders, then a file and all the others.
            Some(if answers == 3 {
                FailureAnswer::SkipAll
            } else {
                FailureAnswer::Skip
            })
        });
        let mut folders = run.names()[..2].to_vec();
        folders.sort();
        assert_eq!(folders, ["empty", "sub"]);
        assert_eq!(run.asked.len(), 3);
        // Two folders, nine files; the tenth was there.
        let left = run.left();
        assert_eq!((left.failed, left.total), (11, 12));
        assert_eq!(run.operation.processed_files, 1);
        assert_eq!(run.operation.total_bytes, 5);
        assert!(album.target.path().join("other.txt").exists());
    }

    #[test]
    fn a_folder_left_out_takes_with_it_what_was_left_out_below() {
        if reads_all() {
            return;
        }
        let album = Album::here();
        let _restore = Restore(album.target.path().into());
        let _sources = Restore(album.root.path().into());
        fs::create_dir(album.path("sub/secret")).unwrap();
        let before = content(&album.root.path().join("album"));
        fs::create_dir(album.target.path().join("album")).unwrap();
        set_mode(&album.path("sub/secret"), 0);
        set_mode(&album.target.path().join("album"), 0o555);
        let run = run(album.operation(FileOpType::Copy), |item| {
            let folder = item.source.is_dir();
            Some(if folder {
                FailureAnswer::Skip
            } else {
                FailureAnswer::SkipAll
            })
        });
        let mut names = run.names();
        assert_eq!(names.remove(0), "secret");
        assert!(names.contains(&"sub".to_owned()), "{names:?}");
        let left = run.left();
        assert_eq!((left.failed, left.total), (12, 12), "{left:?}");
        assert!(!left.names.iter().any(|name| name.contains("secret")));

        set_mode(&album.path("sub/secret"), 0o755);
        set_mode(&album.target.path().join("album"), 0o755);
        let retry = super::run(run.operation.left_out_retry().unwrap(), |_| None);
        assert_eq!(retry.operation.status, OpStatus::Completed);
        assert_eq!(content(&album.target.path().join("album")), before);
    }

    #[test]
    fn a_move_does_not_copy_what_its_folder_keeps() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let album = Album::new(target);
        let _restore = Restore(album.root.path().into());
        set_mode(&album.path("sub"), 0o555);
        let run = run(album.operation(FileOpType::Move), |_| {
            Some(FailureAnswer::SkipAll)
        });
        assert_eq!(run.left().failed, 2);
        assert_eq!(content(&album.copied("sub")).len(), 0);
        assert!(album.path("sub/a.jpg").exists());
        // The folder made for them goes with the rest at Undo.
        undo(&run);
        assert!(content(album.target.path()).is_empty());
    }
}
