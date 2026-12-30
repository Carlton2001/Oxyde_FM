//! A file written from the image the clipboard held, its Undo and its Redo. It is removed
//! only while it is the one that was written, unchanged, and nothing is ever replaced.
//! Where the user's rights do not reach, an administrator makes the change. Blocking.
use super::administered_undo::Reach;
use super::link_history::{self, Side};
use crate::models::error::{LinkHistoryFailure, NewFolderHistoryIssue as Issue};
use crate::models::transaction::{HistoryFileIdentity, NewLink, PastedFile, TransactionType};
use crate::models::{Transaction, TransactionDetails};
use crate::platform::{AdministratorError, NewLinkContent, ProtectedChange};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn failure(issue: Issue, path: &Path) -> io::Error {
    io::Error::other(LinkHistoryFailure {
        issue,
        path: path.to_string_lossy().into_owned(),
    })
}

fn record(path: PathBuf, bytes: &[u8], identity: Option<HistoryFileIdentity>) -> PastedFile {
    PastedFile {
        path,
        length: bytes.len() as u64,
        digest: *blake3::hash(bytes).as_bytes(),
        identity,
        bytes: None,
    }
}

/// Writes `bytes` in a new file at `path`, `AlreadyExists` when the name is taken. A
/// write that fails leaves no file.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<PastedFile> {
    let file = link_history::write_new(path, bytes)?;
    Ok(record(path.to_path_buf(), bytes, identity_of(&file)))
}

/// A temporary folder only the user reads: what is handed to an administrator from it
/// may be private.
pub fn private_folder() -> io::Result<tempfile::TempDir> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
    }
    #[cfg(not(unix))]
    tempfile::tempdir()
}

/// The record of a file an administrator wrote at `path` with `written`'s contents.
pub fn written_at(written: PastedFile, path: PathBuf) -> PastedFile {
    let identity = File::open(&path).ok().and_then(|file| identity_of(&file));
    PastedFile {
        path,
        identity,
        ..written
    }
}

/// Without a proof the file stands, and the history leaves it alone.
fn identity_of(file: &File) -> Option<HistoryFileIdentity> {
    HistoryFileIdentity::from_file(file)
        .map_err(|error| log::warn!("No identity for a pasted file: {error}"))
        .ok()
}

/// The history entry of the file a paste wrote.
pub fn transaction(pasted: PastedFile) -> Transaction {
    let details = TransactionDetails {
        paths: vec![crate::utils::path_text::encode(&pasted.path)],
        pasted_file: Some(pasted),
        ..Default::default()
    };
    Transaction::new(TransactionType::PastedImage, details)
}

fn entry(details: &mut TransactionDetails) -> io::Result<&mut PastedFile> {
    details
        .pasted_file
        .as_mut()
        .ok_or_else(|| io::Error::other("The history names no pasted file"))
}

/// The contents of `found` when it is the file written, unchanged.
fn verified(pasted: &PastedFile, found: &File, path: &Path) -> io::Result<Vec<u8>> {
    let identity = pasted
        .identity
        .ok_or_else(|| failure(Issue::Unverified, &pasted.path))?;
    let changed = || failure(Issue::Changed, &pasted.path);
    let metadata = found.metadata()?;
    if !metadata.is_file() || metadata.len() != pasted.length || !identity.matches(found)? {
        return Err(changed());
    }
    let mut contents = Vec::new();
    File::open(path)?
        .take(pasted.length + 1)
        .read_to_end(&mut contents)?;
    if contents.len() as u64 != pasted.length
        || blake3::hash(&contents).as_bytes() != &pasted.digest
    {
        return Err(changed());
    }
    Ok(contents)
}

/// Removes the file if it is as it was written, keeping its bytes for Redo. False when it was
/// deleted since: nothing is left to undo, nor to write again.
pub(crate) fn undo(
    details: &mut TransactionDetails,
    side: Side<'_>,
) -> Result<bool, AdministratorError> {
    let pasted = entry(details)?;
    let contents = RefCell::new(None);
    let check = |found: &File, path: &Path| {
        contents.replace(Some(verified(pasted, found, path)?));
        Ok(())
    };
    let there = link_history::remove_verified(&pasted.path, false, &check, side)?;
    if !there {
        if super::history_gone::gone(&pasted.path, pasted.identity) {
            return Ok(false);
        }
        return Err(failure(Issue::Missing, &pasted.path).into());
    }
    pasted.bytes = contents.into_inner().map(Arc::from);
    Ok(true)
}

/// Writes the file again at its own path, unless something took it.
pub(crate) fn redo(
    details: &mut TransactionDetails,
    side: Side<'_>,
) -> Result<(), AdministratorError> {
    let pasted = entry(details)?;
    let bytes = pasted
        .bytes
        .clone()
        .ok_or_else(|| io::Error::other("The pasted contents are gone"))?;
    let made = link_history::again(
        &NewLink {
            path: pasted.path.clone(),
            content: NewLinkContent::Shortcut(bytes),
            identity: None,
        },
        side,
    )?;
    pasted.identity = made.identity;
    pasted.bytes = None;
    Ok(())
}

/// The file of an entry an administrator would undo or redo, when it reaches it.
pub(crate) fn administered(
    details: &TransactionDetails,
    undoing: bool,
    reach: Reach<'_>,
) -> Option<PathBuf> {
    let path = &details.pasted_file.as_ref()?.path;
    let change = if undoing {
        ProtectedChange::Remove { item: path }
    } else {
        ProtectedChange::AddFile {
            folder: path.parent()?,
        }
    };
    reach(change).then(|| path.clone())
}

#[cfg(test)]
#[path = "pasted_file/tests/history.rs"]
mod tests;
