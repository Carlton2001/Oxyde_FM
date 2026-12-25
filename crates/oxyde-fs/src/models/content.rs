//! What history knows of a copied file's content, for Undo and Redo to act on it alone.
use super::transaction::HistoryFileIdentity;
use crate::platform::{platform, ChangeProof};
use std::{fs::File, io, path::PathBuf, time::SystemTime};

/// A file at one moment, on a volume whose change time only the kernel sets: equal twice,
/// nothing wrote the file in between, even through a program that put its dates back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    identity: HistoryFileIdentity,
    length: u64,
    modified: SystemTime,
    changed: SystemTime,
}

impl FileStamp {
    /// None where the volume proves nothing by itself: FAT, NTFS, a share. Always on
    /// Windows, where the proof may cost a read of the file.
    pub fn of(file: &File) -> io::Result<Option<Self>> {
        if !cfg!(target_os = "linux") {
            return Ok(None);
        }
        let Some(change) = platform()
            .file_changed(file)?
            .filter(|change| change.proof == ChangeProof::Kernel)
        else {
            return Ok(None);
        };
        let metadata = file.metadata()?;
        Ok(Some(Self {
            identity: HistoryFileIdentity::from_file(file)?,
            length: metadata.len(),
            modified: metadata.modified()?,
            changed: change.time,
        }))
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    /// Whether another file has the length and the modification date of this one: a copy
    /// just given its source's date loses it to any write.
    pub fn dated_as(&self, other: &Self) -> bool {
        self.length == other.length && self.modified == other.modified
    }

    /// The same file after a rename of ours, which moved its change time. None if it is
    /// not the same, or was written meanwhile.
    pub fn renamed(&self, file: &File) -> io::Result<Option<Self>> {
        Ok(Self::of(file)?.filter(|now| now.identity == self.identity && now.dated_as(self)))
    }
}

/// A copy that shares its source's blocks, and both files as the copy left them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedContent {
    pub source: FileStamp,
    pub copy: FileStamp,
}

/// What proves a copy's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopiedContent {
    /// The BLAKE3 of its bytes, read back.
    Hash(String),
    /// Never read: sharing its source's blocks, it could only be compared with itself.
    Shared(SharedContent),
}

/// A copy history can prove without a hash.
#[derive(Clone, Debug)]
pub struct SharedCopy {
    pub source: PathBuf,
    pub path: PathBuf,
    pub content: SharedContent,
}

#[cfg(all(test, target_os = "linux"))]
#[path = "content/tests/stamps.rs"]
mod tests;
