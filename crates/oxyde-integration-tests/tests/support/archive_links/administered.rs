//! Extractions and copies out of an archive into a folder that only an administrator changes,
//! whom a stand-in plays with the rights of the test.
use super::*;
use oxyde_fs::systems::file_ops::FileOperation;
use oxyde_platform_api::platform::{
    Administrator, AdministratorError, BatchControl, BatchOutcome, LinkTarget, ProtectedCopy,
    ProtectedRemoval,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize},
    Arc, Mutex,
};

/// Counts what it creates, and cancels the operation once it has made `last` files.
#[derive(Default)]
struct Side {
    made: AtomicUsize,
    /// The private folders it was given files of.
    private: Mutex<BTreeSet<PathBuf>>,
    last: Option<(usize, Arc<AtomicBool>)>,
}

type Done<T> = Result<T, AdministratorError>;

fn refused<T>() -> Done<T> {
    Err(std::io::Error::other("not expected here").into())
}

impl Administrator for Side {
    fn create_folder(&self, path: &Path) -> Done<PathBuf> {
        fs::create_dir(path)?;
        self.made.fetch_add(1, Ordering::Relaxed);
        Ok(path.to_path_buf())
    }
    fn create_file(&self, _: &Path, _: Option<&Path>) -> Done<PathBuf> {
        refused()
    }
    fn rename(&self, _: &Path, _: &Path, _: bool) -> Done<PathBuf> {
        refused()
    }
    fn remove_empty_folder(&self, path: &Path) -> Done<()> {
        Ok(fs::remove_dir(path)?)
    }
    fn copy_files(
        &self,
        files: Vec<ProtectedCopy>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let copied = files.into_iter().map(|copy| {
            if control.cancelled() {
                return BatchOutcome::NotReached;
            }
            assert!(copy.path.symlink_metadata().is_err());
            let private = copy.source.ancestors().find(|folder| {
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("oxyde-extract-")
            });
            self.private
                .lock()
                .unwrap()
                .extend(private.map(Path::to_path_buf));
            // By its path, as Windows does.
            fs::copy(&copy.source, &copy.path).unwrap();
            #[cfg(unix)]
            if let Some(mode) = copy.mode {
                set_mode(&copy.path, mode).unwrap();
            }
            let made = self.made.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some((last, cancel)) = &self.last {
                cancel.fetch_or(made >= *last, Ordering::Relaxed);
            }
            BatchOutcome::Done(copy.path)
        });
        copied.collect()
    }
    fn remove_files(
        &self,
        files: Vec<ProtectedRemoval>,
        _: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let removed = files.into_iter().map(|removal| {
            fs::remove_file(&removal.path).unwrap();
            BatchOutcome::Done(removal.path)
        });
        removed.collect()
    }
    fn replace_file(&self, _: &Path, _: &Path) -> Done<()> {
        refused()
    }
    #[cfg(unix)]
    fn create_link(&self, path: &Path, target: &LinkTarget) -> Done<()> {
        use std::os::unix::ffi::OsStrExt;
        let target = std::ffi::OsStr::from_bytes(target.data());
        Ok(std::os::unix::fs::symlink(target, path)?)
    }
    #[cfg(unix)]
    fn restore_folder(
        &self,
        path: &Path,
        source: &oxyde_platform_api::platform::DirectoryAttributes,
    ) -> Done<()> {
        Ok(source.mode.map_or(Ok(()), |mode| set_mode(path, mode))?)
    }
    /// Whatever its permissions, as root.
    #[cfg(unix)]
    fn read(&self, path: &Path, each: &mut dyn FnMut(&[u8]) -> std::io::Result<()>) -> Done<()> {
        let given = fs::metadata(path)?.permissions();
        set_mode(path, 0o600)?;
        let bytes = fs::read(path);
        fs::set_permissions(path, given)?;
        Ok(each(&bytes?)?)
    }
    #[cfg(not(unix))]
    fn create_link(&self, _: &Path, _: &LinkTarget) -> Done<()> {
        refused()
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode))
}

impl Side {
    /// Exactly one private folder was read from, and it is gone.
    fn left_nothing(&self) {
        let private = self.private.lock().unwrap();
        assert_eq!(private.len(), 1, "{private:?}");
        assert!(private.iter().all(|folder| !folder.exists()));
    }
}

/// Has `side` extract `archive` at `target`, in the closed folder that holds it. Also returns
/// where it went.
fn extract_by(
    side: &Arc<Side>,
    archive: &Path,
    target: &Path,
    cancel: Option<Arc<AtomicBool>>,
) -> (Result<(), String>, PathBuf) {
    let sources = vec![archive.to_path_buf()];
    let target = target.to_path_buf();
    let mut operation = FileOperation::new(
        FileOpType::Extract,
        sources.clone(),
        Some(target.clone()),
        None,
    )
    .administered_by(target.parent().unwrap(), side.clone());
    if let Some(cancel) = cancel {
        operation.cancel_flag = cancel;
    }
    let operation = Arc::new(Mutex::new(operation));
    let done = FileOperationManager::perform_extract(&operation, sources, Some(target));
    let destination = operation.lock().unwrap().destination.clone();
    (done, destination.unwrap())
}

/// The time the user takes to answer does not count against that of the extraction.
pub fn a_late_agreement_does_not_shorten_the_extraction() {
    use crate::archive_questions::answering;
    use oxyde_archive::systems::archive_operations::extract_within;
    use oxyde_archive_protocol::utils::archive_limits::ArchiveLimits;
    use oxyde_fs::systems::file_ops::FailureAnswer;
    use std::time::Duration;
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        write_zip(&archive, &[File("a.txt", "a")]);
        let closed = temp.path().join("closed");
        fs::create_dir(&closed).unwrap();
        let side = Arc::new(Side::default());
        let (sources, target) = (vec![archive], closed.join("target"));
        let kind = FileOpType::Extract;
        let operation = FileOperation::new(kind, sources.clone(), Some(target.clone()), None)
            .administered_once_asked(&closed, side.clone());
        let limits = ArchiveLimits {
            max_duration: Duration::from_secs(8),
            ..ArchiveLimits::EXTRACTION
        };
        let answer = |_: &_| {
            std::thread::sleep(Duration::from_secs(9));
            FailureAnswer::Administrator { owner: None }
        };
        let work = |op: &_| extract_within(op, sources, Some(target.clone()), limits);
        let (done, asked) = answering(operation, answer, work);
        assert_eq!((done, asked.len()), (Ok(()), 1));
        assert_eq!(contents(&target)["a.txt"], "a");
        side.left_nothing();
    });
}

/// `extracted_items_keep_the_permissions_of_the_archive`, those that close an item included.
#[cfg(unix)]
pub fn extracted_items_get_the_permissions_of_the_archive_as_administrator() {
    check_permissions(|archive, target| {
        let side = Arc::new(Side::default());
        extract_by(&side, archive, target, None).0.unwrap();
        side.left_nothing();
    });
}

fn items() -> Vec<Item> {
    vec![
        Folder("docs"),
        File("docs/a.txt", "a"),
        Folder("docs/empty"),
        link("docs/link", "a.txt"),
        link("docs/out", "../../out"),
        File("top.txt", "top"),
    ]
}

/// The links of `items` left out, those that may lead outside first.
fn told(creates: bool) -> BTreeMap<MemberLeft, usize> {
    let mut told = BTreeMap::from([(MemberLeft::Outside, 1)]);
    if !creates {
        told.insert(MemberLeft::Protected, 1);
    }
    told
}

fn there(closed: &Path, creates: bool) -> BTreeMap<String, String> {
    let mut items = BTreeMap::from([
        ("docs", "folder"),
        ("docs/a.txt", "a"),
        ("docs/empty", "folder"),
        ("top.txt", "top"),
    ]);
    if creates {
        items.insert("docs/link", "-> a.txt");
    }
    let items = items.into_iter();
    let items = items.map(|(name, held)| (name.to_owned(), held.to_owned()));
    let mut there: BTreeMap<_, _> = items.collect();
    assert_eq!(
        there.len(),
        contents(closed).len(),
        "{:?}",
        contents(closed)
    );
    there.retain(|_, held| !held.is_empty());
    there
}

pub fn an_archive_is_extracted_as_administrator() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for archive in every_format(temp.path(), &items()) {
            let closed = temp.path().join("closed");
            fs::create_dir(&closed).unwrap();
            let run = |target: &Path, last: Option<usize>| {
                let cancel = last.map(|_| Arc::new(AtomicBool::new(false)));
                let side = Arc::new(Side {
                    last: last.zip(cancel.clone()),
                    ..Side::default()
                });
                let (done, destination) = extract_by(&side, &archive, target, cancel);
                side.left_nothing();
                (done, destination, side.made.load(Ordering::Relaxed))
            };
            let target = closed.join("target");
            let (done, destination, made) = run(&target, None);
            assert_eq!(left(done), told(cfg!(unix)), "{archive:?}");
            // Two files and three folders, none by the user.
            assert_eq!(made, 5);
            assert!(destination.ends_with("target"));
            assert_eq!(contents(&target), there(&target, cfg!(unix)), "{archive:?}");

            // What is there keeps its name.
            fs::remove_dir_all(target.join("docs")).unwrap();
            let (done, destination, _) = run(&target, None);
            assert_eq!(left(done), told(cfg!(unix)));
            assert!(!destination.ends_with("target"));
            assert_eq!(contents(&destination), there(&destination, cfg!(unix)));
            assert_eq!(contents(&target).len(), 1);
            fs::remove_dir_all(&destination).unwrap();

            let (done, _, made) = run(&closed.join("stopped"), Some(4));
            done.unwrap_err();
            assert!(made >= 4);
            assert_eq!(contents(&closed).len(), 2, "{archive:?}");
            fs::remove_dir_all(&closed).unwrap();
        }
    });
}

pub fn a_compressed_file_is_extracted_as_administrator() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("notes.txt.gz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(b"notes").unwrap();
        fs::write(&archive, gz.finish().unwrap()).unwrap();
        let closed = temp.path().join("closed");
        fs::create_dir(&closed).unwrap();
        for expected in ["notes.txt", "notes (2).txt"] {
            let side = Arc::new(Side::default());
            let (done, destination) = extract_by(&side, &archive, &closed.join("notes"), None);
            done.unwrap();
            side.left_nothing();
            assert!(destination.ends_with(expected), "{destination:?}");
            assert_eq!(fs::read(closed.join(expected)).unwrap(), b"notes");
        }
        assert_eq!(contents(&closed).len(), 2);
    });
}

pub fn items_of_an_archive_are_copied_as_administrator() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        // The folder is only said to be closed: the user may still create links there.
        let creates = creates_links(temp.path());
        for archive in every_format(temp.path(), &items()) {
            let closed = temp.path().join("closed");
            fs::create_dir(&closed).unwrap();
            let sources: Vec<_> = ["docs", "top.txt"].map(|name| archive.join(name)).into();
            let side = Arc::new(Side::default());
            let operation = FileOperation::new(
                FileOpType::Copy,
                sources.clone(),
                Some(closed.clone()),
                None,
            )
            .administered_by(&closed, side.clone());
            let operation = Arc::new(Mutex::new(operation));
            let done = FileOperationManager::perform_copy(
                &operation,
                sources,
                Some(closed.clone()),
                false,
                None,
            );
            assert_eq!(left(done), told(creates), "{archive:?}");
            assert_eq!(side.made.load(Ordering::Relaxed), 4);
            assert_eq!(contents(&closed), there(&closed, creates), "{archive:?}");
            fs::remove_dir_all(&closed).unwrap();
        }
    });
}
