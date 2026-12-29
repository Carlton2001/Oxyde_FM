//! What an administrator may do in a folder the user cannot write in, once the system has
//! asked. The elevated side only creates, renames and removes: Oxyde, with the user's rights,
//! decides, checks the outcome and keeps the history. It gives back nothing it reads.
use std::io;
use std::path::{Path, PathBuf};

/// A change the user's rights may refuse.
#[derive(Debug, Clone, Copy)]
pub enum ProtectedChange<'a> {
    AddFile { folder: &'a Path },
    AddFolder { folder: &'a Path },
    Rename { item: &'a Path },
    Remove { item: &'a Path },
}

impl<'a> ProtectedChange<'a> {
    /// The folder whose entries change.
    pub fn folder(&self) -> Option<&'a Path> {
        match *self {
            Self::AddFile { folder } | Self::AddFolder { folder } => Some(folder),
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
    Failed(io::Error),
}

impl std::fmt::Display for AdministratorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Declined => formatter.write_str("Administrator rights were not granted"),
            Self::Unavailable(detail) => {
                write!(formatter, "Administrator rights are unavailable: {detail}")
            }
            Self::Refused(detail) => {
                write!(formatter, "Refused even as administrator: {detail}")
            }
            Self::Lost(detail) => write!(formatter, "The administrator side stopped: {detail}"),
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
}
