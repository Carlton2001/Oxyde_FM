//! What an administrator may do in a folder the user cannot write in, once the system has
//! asked. The elevated side only creates, copies, renames and removes: Oxyde, with the user's
//! rights, decides, checks the outcome and keeps the history.
use super::{DirectoryAttributes, LinkTarget};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// A change the user's rights may refuse.
#[derive(Debug, Clone, Copy)]
pub enum ProtectedChange<'a> {
    AddFile { folder: &'a Path },
    AddFolder { folder: &'a Path },
    AddLink { folder: &'a Path },
    Rename { item: &'a Path },
    Remove { item: &'a Path },
}

impl<'a> ProtectedChange<'a> {
    /// The folder whose entries change.
    pub fn folder(&self) -> Option<&'a Path> {
        match *self {
            Self::AddFile { folder } | Self::AddFolder { folder } | Self::AddLink { folder } => {
                Some(folder)
            }
            Self::Rename { item } | Self::Remove { item } => item.parent(),
        }
    }
}

#[derive(Debug)]
pub enum AdministratorError {
    /// The user dismissed the system's prompt: nothing was done.
    Declined,
    /// The system refused, could not ask, or could not start what acts as administrator:
    /// nothing was done. Linux answers so for a prompt dismissed too.
    Unavailable(String),
    /// Refused even as administrator (a file of the system).
    Refused(String),
    /// What acts as administrator stopped answering: the last change may be done or not.
    Lost(String),
    /// Done, but the system did not say under which name, asked for this path: the item is
    /// there, or beside it with a number.
    Unnamed(String),
    Failed(io::Error),
}

const UNAVAILABLE: &str = "Administrator rights are unavailable: ";
const REFUSED: &str = "Refused even as administrator: ";
const LOST: &str = "The administrator side stopped: ";
const UNNAMED: &str = "The name given as administrator is not known: ";

impl AdministratorError {
    /// Reads back the failure an operation reported as text.
    pub fn from_message(text: &str) -> Option<Self> {
        let detail = |prefix| text.split_once(prefix).map(|(_, detail)| detail.to_owned());
        detail(UNAVAILABLE)
            .map(Self::Unavailable)
            .or_else(|| detail(REFUSED).map(Self::Refused))
            .or_else(|| detail(LOST).map(Self::Lost))
            .or_else(|| detail(UNNAMED).map(Self::Unnamed))
    }
}

impl std::fmt::Display for AdministratorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Declined => formatter.write_str("Administrator rights were not granted"),
            Self::Unavailable(detail) => write!(formatter, "{UNAVAILABLE}{detail}"),
            Self::Refused(detail) => write!(formatter, "{REFUSED}{detail}"),
            Self::Lost(detail) => write!(formatter, "{LOST}{detail}"),
            Self::Unnamed(path) => write!(formatter, "{UNNAMED}{path}"),
            Self::Failed(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for AdministratorError {}

impl From<io::Error> for AdministratorError {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// A file of the user to copy as administrator. `file` is held by the caller, which compares
/// the copy with it afterwards.
#[derive(Clone)]
pub struct ProtectedCopy {
    /// Its resolved path: Windows reads it there, while Linux reads `file`.
    pub source: PathBuf,
    pub file: Arc<File>,
    /// Nobody else may read the copy, whatever the file itself allows: its folder kept them out.
    /// Of no effect on Windows, whose copies take the rights of their folder.
    pub private: bool,
    /// Where it goes.
    pub path: PathBuf,
}

/// A file or a link to remove as administrator: `file` proves which. Opened by the caller, it
/// must share its deletion.
#[derive(Clone)]
pub struct ProtectedRemoval {
    pub path: PathBuf,
    pub file: Arc<File>,
    /// The length and the modification date it was checked with: written since, it stays.
    pub checked: Option<(u64, SystemTime)>,
}

impl ProtectedRemoval {
    /// Whether `found` is as it was checked.
    pub fn unchanged(&self, found: &std::fs::Metadata) -> bool {
        self.checked.is_none_or(|(length, modified)| {
            found.len() == length && found.modified().is_ok_and(|found| found == modified)
        })
    }
}

/// How a batch of changes is followed and stopped, shared with the thread that makes them.
#[derive(Default)]
pub struct BatchControl {
    pub cancel: Arc<AtomicBool>,
    pub pause: Arc<AtomicBool>,
    /// Written so far by this batch.
    pub bytes: AtomicU64,
    /// Told of each file as soon as it exists, where the system leaves an incomplete one behind
    /// when this program ends.
    pub begun: Option<Box<dyn Fn(&Path) + Send + Sync>>,
}

impl BatchControl {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Waits out a pause, `waiting` called meanwhile. False once cancelled.
    pub fn proceeds(&self, waiting: &mut dyn FnMut()) -> bool {
        while self.pause.load(Ordering::Relaxed) && !self.cancelled() {
            waiting();
            std::thread::sleep(Duration::from_millis(50));
        }
        !self.cancelled()
    }
}

/// What became of one change of a batch.
#[derive(Debug)]
pub enum BatchOutcome {
    /// Done, on the item of this path: a name taken meanwhile may be numbered.
    Done(PathBuf),
    Failed(AdministratorError),
    /// Not begun, as the batch stopped before it.
    NotReached,
}

/// An agreement of the system, kept until dropped. Every path is absolute, its folder
/// resolved: no link, no mapped drive. Nothing is ever replaced: a taken name is an
/// `AlreadyExists`, or gets a number from the system where the call says so. Blocking.
pub trait Administrator: Send + Sync {
    /// Creates an empty folder, and returns its path: a name taken meanwhile may be numbered.
    fn create_folder(&self, path: &Path) -> Result<PathBuf, AdministratorError>;
    /// Creates a file, empty or holding what the user's file `contents` holds; as
    /// `create_folder` for the name.
    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError>;
    /// Renames within the folder, and returns the new path, numbered as `create_folder`.
    /// With `case_only`, both names are the same entry.
    fn rename(
        &self,
        path: &Path,
        destination: &Path,
        case_only: bool,
    ) -> Result<PathBuf, AdministratorError>;
    /// Removes a folder for good; one that holds anything stays, `DirectoryNotEmpty`.
    fn remove_empty_folder(&self, path: &Path) -> Result<(), AdministratorError>;
    /// Copies files with their dates, one outcome each, in order. A failure or a cancellation
    /// may leave the next ones out. The copies belong to the administrator, and nobody the
    /// source kept out can read them. Nothing is checked: that is the caller's.
    fn copy_files(
        &self,
        files: Vec<ProtectedCopy>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome>;
    /// Removes files or links for good, once each is found to be the one proved; as
    /// `copy_files` for the outcomes.
    fn remove_files(
        &self,
        files: Vec<ProtectedRemoval>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome>;
    /// The one call that replaces: `path` takes the name `destination`, in the same folder.
    fn replace_file(&self, path: &Path, destination: &Path) -> Result<(), AdministratorError>;
    /// Creates a link, never followed. Only where `AddLink` is in reach.
    fn create_link(&self, _path: &Path, _target: &LinkTarget) -> Result<(), AdministratorError> {
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
    }
    /// Gives a folder it created what a copy keeps of `source`, as far as the system lets it.
    fn restore_folder(
        &self,
        _path: &Path,
        _source: &DirectoryAttributes,
    ) -> Result<(), AdministratorError> {
        Ok(())
    }
    /// Reads a copy its owner alone may read, to compare it: `each` is given its blocks.
    fn read(
        &self,
        _path: &Path,
        _each: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), AdministratorError> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied).into())
    }
}
