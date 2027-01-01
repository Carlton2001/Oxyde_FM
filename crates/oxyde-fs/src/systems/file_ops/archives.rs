//! What the engine asks of archives, without naming their types. The application installs
//! one implementation before any operation ([`install`]); the engine keeps scheduling,
//! progress, cancellation and history, and delegates every effect inside an archive.
use super::FileOperation;
use crate::models::error::{MemberLeft, MemberNameFailure};
use crate::models::{CommandError, ConflictAction, ConflictEntry};
use crate::platform::LinkTarget;
use std::any::Any;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Data an operation carries for the archive side, opaque to the engine: the password a
/// new archive or a rebuild encrypts with. Clones share the value; `Debug` shows none of it.
#[derive(Clone, Default)]
pub struct ArchiveContext(Option<Arc<dyn Any + Send + Sync>>);

impl ArchiveContext {
    pub fn new<T: Any + Send + Sync>(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }

    /// The value, when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.as_deref()?.downcast_ref()
    }
}

impl std::fmt::Debug for ArchiveContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(if self.0.is_some() {
            "ArchiveContext(..)"
        } else {
            "ArchiveContext(None)"
        })
    }
}

/// The archive operations of the engine. Each one reports progress and honours pause and
/// cancellation through the operation (`archive_checkpoint`, `archive_progress`), and leaves
/// in it the effects history may record.
pub trait ArchiveOperations: Send + Sync {
    /// `path` names an entry inside an archive, not the archive itself.
    fn virtual_source(&self, path: &Path) -> bool;
    /// `path` is an archive or a folder inside one.
    fn virtual_destination(&self, path: &Path) -> bool;
    /// Copies or moves `sources` when one of them or `destination` lies in an archive. The
    /// files go through temporary views, copied by the engine itself.
    fn transfer(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String>;
    /// Removes the entries of archives among `sources`, archive after archive, recording
    /// each one's sources as done. Returns the sources outside archives, None when cancelled.
    fn remove_entries(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: &[PathBuf],
    ) -> Result<Option<Vec<PathBuf>>, String>;
    /// Creates in `parent`, a folder of an archive, the first free name among `names`.
    fn create_folder(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        parent: &Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> Result<PathBuf, String>;
    /// Creates the archive `destination` from `sources`.
    fn compress(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String>;
    /// Extracts the archive `sources[0]` into `destination`.
    fn extract(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String>;
    /// Runs `check` on temporary views of the archives `sources` and `target` reach, and
    /// returns its conflicts at their paths in the archives. `op` may be stopped meanwhile.
    fn check_conflicts(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError>;
    /// Why an archive does not take the name of `path`, an item to copy into its view.
    fn refused_name(&self, path: &Path) -> Option<MemberNameFailure>;
    /// The bounds of a copy into temporary views, applied while it plans.
    fn view_budget(&self) -> Box<dyn ArchiveViewBudget>;
}

/// A temporary view of an archive lent to a copy. The archive side owns the view until the
/// end of the transfer's effects; the guard only reaches it while it lives.
pub trait ArchiveViewGuard: Send + Sync + std::fmt::Debug {
    /// Refuses beforehand the `count` entries the copy will add, if the view could not hold
    /// them all open.
    fn set_aside(&self, count: usize) -> std::io::Result<()>;
    /// Records `file`, created at `path` by the copy, as part of the view.
    fn adopt_created(
        &self,
        path: &Path,
        file: &std::fs::File,
        directory: bool,
    ) -> std::io::Result<()>;
    /// Checks that `file`, opened at `path`, belongs to the view.
    fn verify(&self, path: &Path, file: &std::fs::File) -> std::io::Result<()>;
    /// Removes the entry of the view at `path`, which the copy replaces.
    fn remove_replacement(&self, path: &Path) -> std::io::Result<()>;
}

/// The links of the archives a transfer has views of, which hold none: a small file stands for
/// each. One that goes from a view to another is copied as any file.
pub trait ArchiveViewLinks: Send + Sync + std::fmt::Debug {
    /// The size of the files that stand for links: no other file has to be asked about.
    fn size(&self) -> u64;
    /// What `file`, in a view, gives at `place` from the folder it goes to. None for a file as
    /// any other.
    fn leaving(&self, file: &std::fs::File, place: &Path) -> std::io::Result<Option<Leaving>>;
    /// The content of the file that stands in a view for the link `path`, which leads to
    /// `target`. Refused, naming it, when an archive cannot store it. None when it has to come
    /// back from its place in the archive, `returns_to`, and no extraction would create it.
    fn entering(
        &self,
        path: &Path,
        target: &LinkTarget,
        returns_to: Option<&Path>,
    ) -> std::io::Result<Option<Vec<u8>>>;
}

/// What an archive gives in the place of one of its links.
#[derive(Debug)]
pub enum Leaving {
    Link(LinkTarget),
    /// Nothing: the link stays in the archive.
    Left(MemberLeft),
}

/// Entries, sizes, names and time a copy into temporary views may take.
pub trait ArchiveViewBudget {
    /// Refuses more selected entries than an archive may hold.
    fn check_entry_count(&self, count: usize) -> std::io::Result<()>;
    /// Entries the views may still take, and their limit.
    fn remaining_entries(&self) -> (usize, usize);
    fn checkpoint(
        &self,
        checkpoint: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()>;
    /// Leaves out the time the user took to answer.
    fn exclude_wait(&self, wait: std::time::Duration);
    /// Charges an entry of `size` bytes, named `name` in the archive.
    fn entry(&self, name: &str, size: u64) -> Result<(), String>;
}

/// For programs that run the engine on ordinary files only, such as the copy and deletion
/// benchmarks: no path lies in an archive, and archive operations are refused.
#[doc(hidden)]
pub struct WithoutArchives;

const WITHOUT_ARCHIVES: &str = "This program does not handle archives";

impl ArchiveOperations for WithoutArchives {
    fn virtual_source(&self, _path: &Path) -> bool {
        false
    }
    fn virtual_destination(&self, _path: &Path) -> bool {
        false
    }
    fn transfer(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        _sources: Vec<PathBuf>,
        _destination: Option<PathBuf>,
        _is_move: bool,
        _resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String> {
        Err(WITHOUT_ARCHIVES.into())
    }
    fn remove_entries(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        sources: &[PathBuf],
    ) -> Result<Option<Vec<PathBuf>>, String> {
        Ok(Some(sources.to_vec()))
    }
    fn create_folder(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        _parent: &Path,
        _names: &mut dyn Iterator<Item = String>,
    ) -> Result<PathBuf, String> {
        Err(WITHOUT_ARCHIVES.into())
    }
    fn compress(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        _sources: Vec<PathBuf>,
        _destination: Option<PathBuf>,
    ) -> Result<(), String> {
        Err(WITHOUT_ARCHIVES.into())
    }
    fn extract(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        _sources: Vec<PathBuf>,
        _destination: Option<PathBuf>,
    ) -> Result<(), String> {
        Err(WITHOUT_ARCHIVES.into())
    }
    fn check_conflicts(
        &self,
        _op: &Arc<Mutex<FileOperation>>,
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError> {
        check(sources, target)
    }
    fn refused_name(&self, _path: &Path) -> Option<MemberNameFailure> {
        None
    }
    fn view_budget(&self) -> Box<dyn ArchiveViewBudget> {
        unreachable!("no archive view is lent without archive operations")
    }
}

static OPERATIONS: OnceLock<&'static dyn ArchiveOperations> = OnceLock::new();

pub fn install(operations: &'static dyn ArchiveOperations) {
    assert!(
        OPERATIONS.set(operations).is_ok(),
        "Archive operations already installed"
    );
}

pub fn archive_operations() -> &'static dyn ArchiveOperations {
    *OPERATIONS
        .get()
        .expect("Archive operations must be installed before use")
}
