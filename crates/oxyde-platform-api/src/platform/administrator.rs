//! What an administrator may do in a folder the user cannot write in, once the system has
//! asked. The elevated side only creates, copies, renames, recycles and removes: Oxyde, with
//! the user's rights, decides, checks the outcome and keeps the history.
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
    AddFile {
        folder: &'a Path,
    },
    AddFolder {
        folder: &'a Path,
    },
    AddLink {
        folder: &'a Path,
    },
    Rename {
        item: &'a Path,
    },
    Remove {
        item: &'a Path,
    },
    /// A folder the user may remove, to recycle whole for what it holds, which they may not.
    /// The caller knows it was refused.
    RemoveHolder {
        item: &'a Path,
    },
}

impl<'a> ProtectedChange<'a> {
    /// The folder whose entries change.
    pub fn folder(&self) -> Option<&'a Path> {
        match *self {
            Self::AddFile { folder } | Self::AddFolder { folder } | Self::AddLink { folder } => {
                Some(folder)
            }
            Self::Rename { item } | Self::Remove { item } | Self::RemoveHolder { item } => {
                item.parent()
            }
        }
    }

    /// The item whose name goes.
    pub fn taken(&self) -> Option<&'a Path> {
        match *self {
            Self::Rename { item } | Self::Remove { item } | Self::RemoveHolder { item } => {
                Some(item)
            }
            Self::AddFile { .. } | Self::AddFolder { .. } | Self::AddLink { .. } => None,
        }
    }
}

/// Folders this computer or its user does not work without, and those above them: no
/// administrator is asked to delete, move or rename them. What they hold is not concerned. Goes
/// by the name alone: `leads_to_system_folder` before a change.
pub fn is_system_folder(path: &Path) -> bool {
    path.parent().is_none() || takes_one_of(named(), &spelled(path))
}

/// Whether `is_system_folder` is true of something in `folder`.
pub fn holds_system_folder(folder: &Path) -> bool {
    holds_one_of(named(), &spelled(folder))
}

/// As `is_system_folder`, under whatever name the folder is given. A link to one is only a
/// link. Blocking.
pub fn leads_to_system_folder(path: &Path) -> bool {
    static FOLDERS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    if is_system_folder(path) {
        return true;
    }
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let Ok(folder) = std::fs::canonicalize(folder) else {
        return false;
    };
    let folders = FOLDERS.get_or_init(|| {
        let real = named().iter().filter_map(|it| it.canonicalize().ok());
        let real = real.map(|it| spelled(&it));
        named().iter().cloned().chain(real).collect()
    });
    if !holds_one_of(folders, &spelled(&folder)) {
        return false;
    }
    let entry = folder.join(name);
    let itself = match std::fs::symlink_metadata(&entry) {
        // Windows may know it under a short name too.
        Ok(found) if !found.is_symlink() => entry.canonicalize().unwrap_or(entry),
        _ => entry,
    };
    takes_one_of(folders, &spelled(&itself))
}

fn takes_one_of(folders: &[PathBuf], path: &Path) -> bool {
    folders.iter().any(|folder| folder.starts_with(path))
}

fn holds_one_of(folders: &[PathBuf], path: &Path) -> bool {
    let below = |folder: &PathBuf| folder != path && folder.starts_with(path);
    folders.iter().any(below)
}

/// The folders, as `spelled` writes them.
fn named() -> &'static [PathBuf] {
    static FOLDERS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    FOLDERS.get_or_init(|| {
        let folders = listed().into_iter().filter(|folder| folder.is_absolute());
        folders.map(|folder| spelled(&folder)).collect()
    })
}

#[cfg(target_os = "windows")]
fn spelled(path: &Path) -> PathBuf {
    super::hardware_paths::plain_path(path)
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
        .into()
}

#[cfg(not(target_os = "windows"))]
fn spelled(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
fn listed() -> Vec<PathBuf> {
    let named = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let windows = named("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let users = windows.parent().map(|drive| drive.join("Users"));
    let own = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "USERPROFILE",
    ];
    let own = own.into_iter().filter_map(named);
    let system = ["System32", "SysWOW64", "WinSxS"].map(|name| windows.join(name));
    own.chain(users).chain(system).chain([windows]).collect()
}

#[cfg(not(target_os = "windows"))]
fn listed() -> Vec<PathBuf> {
    const FOLDERS: [&str; 23] = [
        "/bin",
        "/boot",
        "/dev",
        "/efi",
        "/etc",
        "/home",
        "/lib",
        "/lib32",
        "/lib64",
        "/nix",
        "/proc",
        "/root",
        "/run",
        "/sbin",
        "/sys",
        "/usr",
        "/usr/bin",
        "/usr/lib",
        "/usr/lib32",
        "/usr/lib64",
        "/usr/sbin",
        "/var",
        "/var/lib",
    ];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    FOLDERS.map(PathBuf::from).into_iter().chain(home).collect()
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
    /// The permissions to give the copy, where they are not those of `file`: what an archive
    /// says of it. Of no effect on Windows.
    pub mode: Option<u32>,
    /// Where it goes.
    pub path: PathBuf,
}

/// An item to remove or recycle as administrator: `file` proves which. Opened by the caller, it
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

/// Told of a file as soon as it exists.
pub type Begun = Box<dyn Fn(&Path) + Send + Sync>;

/// How a batch of changes is followed and stopped, shared with the thread that makes them.
#[derive(Default)]
pub struct BatchControl {
    pub cancel: Arc<AtomicBool>,
    pub pause: Arc<AtomicBool>,
    /// Written so far by this batch.
    pub bytes: AtomicU64,
    /// Told of each file as soon as it exists, where the system leaves an incomplete one behind
    /// when this program ends.
    pub begun: Option<Begun>,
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
    /// Sends items to the user's Recycle Bin, folders whole, once each is found to be the one
    /// proved; as `copy_files` for the outcomes, whose paths are those in the bin. Only where
    /// `administrator_recycles`.
    fn recycle(
        &self,
        items: Vec<ProtectedRemoval>,
        _control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let refused = || io::Error::from(io::ErrorKind::Unsupported).into();
        let outcomes = items.iter().map(|_| BatchOutcome::Failed(refused()));
        outcomes.collect()
    }
    /// Moves an item of the Recycle Bin back, and returns its path, numbered as
    /// `create_folder`.
    fn restore(&self, _item: &Path, _path: &Path) -> Result<PathBuf, AdministratorError> {
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
    }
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

#[cfg(test)]
#[path = "administrator/tests/system_folders.rs"]
mod tests;
