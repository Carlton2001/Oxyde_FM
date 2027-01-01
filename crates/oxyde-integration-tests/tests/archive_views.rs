//! Copies into a folder that stands for the view of an archive, whose limits and refusals the
//! tests decide. No archive is read or written.
use oxyde_core::models::error::{MemberLeft, MemberNameFailure};
use oxyde_fs::models::{CommandError, ConflictEntry};
use oxyde_fs::systems::file_ops::archives::{
    self, ArchiveOperations, ArchiveViewBudget, ArchiveViewLinks, Leaving, WithoutArchives,
};
use oxyde_fs::systems::file_ops::{
    FailedItem, FailureAnswer, FileOpType, FileOperation, FileOperationManager,
};
use oxyde_platform_api::{models::ConflictAction, platform::LinkTarget};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

type Operation = Arc<Mutex<FileOperation>>;

/// No path lies in an archive: the views are only lent to the operations.
struct Views;

impl ArchiveOperations for Views {
    fn virtual_source(&self, _: &Path) -> bool {
        false
    }
    fn virtual_destination(&self, _: &Path) -> bool {
        false
    }
    fn transfer(
        &self,
        op: &Operation,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String> {
        WithoutArchives.transfer(op, sources, destination, is_move, resolutions)
    }
    fn remove_entries(
        &self,
        op: &Operation,
        sources: &[PathBuf],
    ) -> Result<Option<Vec<PathBuf>>, String> {
        WithoutArchives.remove_entries(op, sources)
    }
    fn create_folder(
        &self,
        op: &Operation,
        parent: &Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> Result<PathBuf, String> {
        WithoutArchives.create_folder(op, parent, names)
    }
    fn compress(
        &self,
        op: &Operation,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        WithoutArchives.compress(op, sources, destination)
    }
    fn extract(
        &self,
        op: &Operation,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        WithoutArchives.extract(op, sources, destination)
    }
    fn check_conflicts(
        &self,
        op: &Operation,
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError> {
        WithoutArchives.check_conflicts(op, sources, target, check)
    }
    fn refused_name(&self, path: &Path) -> Option<MemberNameFailure> {
        oxyde_platform_api::utils::archive_security::refused_name(path)
    }
    fn view_budget(&self) -> Box<dyn ArchiveViewBudget> {
        #[cfg(windows)]
        return Box::new(lent::Budget::default());
        #[cfg(not(windows))]
        WithoutArchives.view_budget()
    }
}

/// Stands for the links that enter the view.
#[derive(Debug)]
struct Links {
    /// Replaces the link once it is planned.
    relinked: Option<PathBuf>,
}

const STAND_IN: &str = "stands for the link";

impl ArchiveViewLinks for Links {
    fn size(&self) -> u64 {
        STAND_IN.len() as u64
    }
    fn leaving(&self, _: &fs::File, _: &Path) -> io::Result<Option<Leaving>> {
        Ok(Some(Leaving::Left(MemberLeft::Unreadable)))
    }
    fn entering(
        &self,
        path: &Path,
        _: &LinkTarget,
        _: Option<&Path>,
    ) -> io::Result<Option<Vec<u8>>> {
        if let Some(target) = &self.relinked {
            unlink(path);
            link(target, path);
        }
        Ok(Some(STAND_IN.into()))
    }
}

#[cfg(unix)]
fn link(target: &Path, path: &Path) {
    std::os::unix::fs::symlink(target, path).unwrap();
}
/// A junction needs no right.
#[cfg(windows)]
fn link(target: &Path, path: &Path) {
    let mut command = std::process::Command::new("cmd");
    let made = command.args(["/C", "mklink", "/J"]).arg(path).arg(target);
    assert!(made.output().unwrap().status.success());
}
fn unlink(path: &Path) {
    #[cfg(unix)]
    fs::remove_file(path).unwrap();
    #[cfg(windows)]
    fs::remove_dir(path).unwrap();
}

struct Files {
    temp: tempfile::TempDir,
    view: PathBuf,
}

impl Files {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let view = temp.path().join("view");
        fs::create_dir(&view).unwrap();
        // As the views of archives.
        let view = fs::canonicalize(view).unwrap();
        Self { temp, view }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    /// Links `link` to a folder, and gives another one it may lead to.
    fn link(&self) -> (PathBuf, PathBuf) {
        let [first, second] = ["first", "second"].map(|name| self.path(name));
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        link(&first, &self.path("link"));
        (self.path("link"), second)
    }

    fn operation(&self, sources: &[PathBuf], links: Links) -> FileOperation {
        let kind = FileOpType::Copy;
        let target = Some(self.view.clone());
        let op = FileOperation::new(kind, sources.to_vec(), target, None);
        let mut op = op.asking_about_failures();
        op.set_archive_path_mappings(vec![(self.view.clone(), self.path("a.zip"))]);
        op.set_archive_view_links(Arc::new(links));
        op
    }

    /// Copies the sources of `op` into the view, each to replace what has its name there.
    fn copy(
        &self,
        op: FileOperation,
        mut answer: impl FnMut(&FailedItem) -> FailureAnswer + Send + 'static,
    ) -> (Result<(), String>, Vec<FailedItem>) {
        let sources = op.sources.clone();
        let replaced = sources
            .iter()
            .map(|path| (path.to_str().unwrap().to_owned(), ConflictAction::Replace))
            .collect();
        let op = Arc::new(Mutex::new(op));
        let (done, waiting) = (Arc::new(AtomicBool::new(false)), op.clone());
        let ended = done.clone();
        let user = std::thread::spawn(move || {
            let mut asked = Vec::new();
            while !ended.load(Ordering::Acquire) {
                let item = waiting.lock().unwrap().failed_item();
                if let Some(item) = item {
                    let answer = answer(&item);
                    let op = waiting.lock().unwrap();
                    assert!(op.answer_failure(item.question, answer));
                    asked.push(item);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            asked
        });
        let target = Some(self.view.clone());
        let result =
            FileOperationManager::perform_copy(&op, sources, target, false, Some(replaced));
        done.store(true, Ordering::Release);
        (result, user.join().unwrap())
    }

    /// What the view holds, by name.
    fn held(&self) -> Vec<(String, String)> {
        let items = fs::read_dir(&self.view).unwrap().map(|item| {
            let item = item.unwrap();
            let name = item.file_name().into_string().unwrap();
            (name, fs::read_to_string(item.path()).unwrap())
        });
        let mut items: Vec<_> = items.collect();
        items.sort();
        items
    }
}

fn held(items: &[(&str, &str)]) -> Vec<(String, String)> {
    let items = items.iter();
    items
        .map(|(name, text)| ((*name).into(), (*text).into()))
        .collect()
}

/// It is another link since the transfer was planned: the member of its name stays.
#[test]
fn a_link_that_changed_replaces_nothing() {
    let files = Files::new();
    let (link, second) = files.link();
    fs::write(files.view.join("link"), "old").unwrap();
    let relinked = Some(second);
    let op = files.operation(&[link], Links { relinked });
    let (result, asked) = files.copy(op, |_| FailureAnswer::Skip);
    assert!(result.is_err());
    assert_eq!((asked.len(), files.held()), (1, held(&[("link", "old")])));
}

#[cfg(windows)]
mod lent {
    use super::*;
    use oxyde_archive_protocol::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
    use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind, FilesNotGiven};
    use oxyde_fs::systems::file_ops::archives::ArchiveViewGuard;
    use std::{cell::Cell, os::windows::fs::OpenOptionsExt};

    thread_local! {
        static LIMITS: Cell<ArchiveLimits> = const { Cell::new(ArchiveLimits::WORKSPACE) };
    }

    pub(super) struct Budget(ArchiveBudget);

    impl Default for Budget {
        fn default() -> Self {
            Self(ArchiveBudget::new(LIMITS.get()))
        }
    }

    impl ArchiveViewBudget for Budget {
        fn check_entry_count(&self, count: usize) -> io::Result<()> {
            self.0.check_entry_count(count)
        }
        fn remaining_entries(&self) -> (usize, usize) {
            let limit = self.0.limits().max_entries;
            (limit, limit)
        }
        fn checkpoint(&self, checkpoint: &mut dyn FnMut() -> io::Result<()>) -> io::Result<()> {
            self.0.checkpoint_mut(checkpoint)
        }
        fn exclude_wait(&self, wait: Duration) {
            self.0.exclude_wait(wait);
        }
        fn entry(&self, name: &str, size: u64) -> Result<(), String> {
            self.0.entry(name, size).map_err(|error| error.to_string())
        }
    }

    /// A view that refuses the file of the link, as many times as `refusals`.
    #[derive(Debug, Default)]
    struct Guard {
        refusals: Mutex<usize>,
    }

    impl ArchiveViewGuard for Guard {
        fn set_aside(&self, _: usize) -> io::Result<()> {
            Ok(())
        }
        fn adopt_created(&self, path: &Path, _: &fs::File, _: bool) -> io::Result<()> {
            let mut refusals = self.refusals.lock().unwrap();
            if *refusals == 0 || !path.ends_with("link") {
                return Ok(());
            }
            *refusals -= 1;
            Err(io::Error::other("Not adopted"))
        }
        fn verify(&self, _: &Path, _: &fs::File) -> io::Result<()> {
            Ok(())
        }
        /// A view leaves what it did not adopt.
        fn remove_replacement(&self, path: &Path) -> io::Result<()> {
            match fs::read(path) {
                Ok(held) if held != STAND_IN.as_bytes() => fs::remove_file(path),
                _ => Ok(()),
            }
        }
    }

    impl Files {
        /// Lends the view, which refuses the file of the link `refusals` times.
        fn lent(&self, sources: &[PathBuf], refusals: usize) -> FileOperation {
            let mut op = self.operation(sources, Links { relinked: None });
            let refusals = Mutex::new(refusals);
            let guard: Arc<dyn ArchiveViewGuard> = Arc::new(Guard { refusals });
            op.set_archive_view_guards(vec![(self.view.clone(), guard)]);
            op
        }
    }

    #[test]
    fn a_link_its_view_refuses_leaves_no_file() {
        for (refusals, answer) in [(1, FailureAnswer::Retry), (9, FailureAnswer::Skip)] {
            let files = Files::new();
            let (link, _) = files.link();
            let op = files.lent(&[link], refusals);
            let mut asked = 0;
            let (result, asked) = files.copy(op, move |_| {
                asked += 1;
                if asked == 1 {
                    answer
                } else {
                    FailureAnswer::Skip
                }
            });
            assert_eq!(asked.len(), 1, "{asked:?}");
            let expected = match answer {
                FailureAnswer::Retry => held(&[("link", STAND_IN)]),
                _ => held(&[]),
            };
            assert_eq!(files.held(), expected);
            assert_eq!(result.is_ok(), answer == FailureAnswer::Retry);
        }
    }

    /// The view no longer holds the member replaced: written again, the archive would lose it.
    #[test]
    fn a_link_refused_once_its_place_is_made_stops_the_copy() {
        let files = Files::new();
        let (link, _) = files.link();
        fs::write(files.view.join("link"), "old").unwrap();
        fs::write(files.path("b.txt"), "b").unwrap();
        let op = files.lent(&[files.path("b.txt"), link], 1);
        let (result, asked) = files.copy(op, |_| FailureAnswer::Skip);
        assert!(asked.is_empty(), "{asked:?}");
        let error = result.unwrap_err();
        assert!(!FilesNotGiven::reported_by(&error), "{error}");
        assert!(error.contains("Not adopted"), "{error}");
        assert_eq!(files.held(), held(&[("b.txt", "b")]));
    }

    /// It is about the archive, not about the folder being listed.
    #[test]
    fn a_limit_of_the_archive_is_no_question_about_a_folder() {
        let files = Files::new();
        let docs = files.path("docs");
        fs::create_dir(&docs).unwrap();
        for name in ["a", "b", "c", "d"] {
            fs::write(docs.join(name), name).unwrap();
        }
        LIMITS.set(ArchiveLimits {
            max_entries: 3,
            ..ArchiveLimits::WORKSPACE
        });
        let (result, asked) = files.copy(files.lent(&[docs], 0), |_| FailureAnswer::Skip);
        assert!(asked.is_empty(), "{asked:?}");
        let error = result.unwrap_err();
        let limit = ArchiveLimitFailure::from_message(&error).expect(&error);
        assert_eq!((limit.kind, limit.limit), (ArchiveLimitKind::Entries, 3));
        assert_eq!(files.held(), []);
    }

    #[test]
    fn the_answers_take_no_time_from_a_view() {
        let files = Files::new();
        let docs = files.path("docs");
        fs::create_dir_all(docs.join("shut")).unwrap();
        fs::write(files.path("alone.txt"), "alone").unwrap();
        fs::write(files.path("last.txt"), "last").unwrap();
        // The first is asked about as it is selected, the other as its folder is listed.
        let _closed = [files.path("alone.txt"), docs.join("shut")].map(|path| {
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(0);
            let options = options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
            options.open(path).unwrap()
        });
        LIMITS.set(ArchiveLimits {
            max_duration: Duration::from_secs(2),
            ..ArchiveLimits::WORKSPACE
        });
        let sources = ["alone.txt", "docs", "last.txt"].map(|name| files.path(name));
        let (result, asked) = files.copy(files.lent(&sources, 0), |_| {
            std::thread::sleep(Duration::from_millis(2100));
            FailureAnswer::Skip
        });
        let error = result.unwrap_err();
        let told = FilesNotGiven::from_message(&error).expect(&error);
        assert_eq!((told.failed, asked.len()), (2, 2), "{told:?}");
        assert_eq!(fs::read(files.view.join("last.txt")).unwrap(), b"last");
    }
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    archives::install(&Views);
}
