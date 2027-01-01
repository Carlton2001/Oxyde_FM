//! Verified history moves; copy only when the filesystem reports a volume boundary.
use crate::models::content::FileStamp;
use crate::platform::platform;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[cfg(test)]
thread_local! {
    pub(crate) static HASH_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

trait MoveIo {
    fn rename(
        &self,
        file: &File,
        source: &Path,
        destination: &Path,
        parents: &super::path_parents::HeldParents,
    ) -> io::Result<()>;
    fn copy(
        &self,
        file: &File,
        source: &Path,
        destination: &Path,
        parent: &File,
        created: &mut dyn FnMut(&File) -> io::Result<()>,
    ) -> io::Result<u64>;
    fn remove(&self, file: &File, path: &Path) -> io::Result<()>;
}
struct NativeIo;
impl MoveIo for NativeIo {
    fn rename(
        &self,
        file: &File,
        source: &Path,
        destination: &Path,
        parents: &super::path_parents::HeldParents,
    ) -> io::Result<()> {
        parents.rename(file, source, destination, false)
    }
    fn copy(
        &self,
        file: &File,
        source: &Path,
        destination: &Path,
        parent: &File,
        created: &mut dyn FnMut(&File) -> io::Result<()>,
    ) -> io::Result<u64> {
        let mut output = None;
        platform().copy_file_with_progress(
            source,
            destination,
            Some(file),
            parent,
            &mut |copy| {
                output = copy.try_clone().ok();
                created(copy)
            },
            &mut |_| Ok(()),
        )?;
        // The copy's own length: the source's would compare it with itself and
        // leave a short copy to the hash check.
        match output {
            Some(output) => Ok(output.metadata()?.len()),
            None => Ok(std::fs::symlink_metadata(destination)?.len()),
        }
    }
    fn remove(&self, file: &File, path: &Path) -> io::Result<()> {
        platform().remove_open_file(file, path)
    }
}

/// What shows, beyond its identity, that a file is still as history knows it.
#[derive(Clone, Debug)]
pub(super) enum Proof {
    /// Moved without being copied: its content was never read.
    Unread,
    /// The BLAKE3 of its bytes, to be read again.
    Hash(String),
    /// Its state since its content was proved.
    Stamp(FileStamp),
}

impl Proof {
    /// Whether `file`, whose identity the caller checked, still holds the content proved.
    pub fn holds(&self, file: &mut File) -> io::Result<bool> {
        match self {
            Self::Unread => Ok(false),
            Self::Hash(expected) => Ok(hash(file)? == *expected),
            Self::Stamp(expected) => Ok(FileStamp::of(file)? == Some(*expected)),
        }
    }
}

pub(super) fn hash(file: &mut File) -> io::Result<String> {
    hash_with(file, &mut || Ok(()))
}
pub(super) fn hash_with(
    file: &mut File,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        checkpoint()?;
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
        #[cfg(test)]
        HASH_BYTES.with(|bytes| bytes.set(bytes.get() + size as u64));
    }
    Ok(hasher.finalize().to_hex().to_string())
}

pub(super) fn hash_file(path: &Path) -> io::Result<String> {
    hash(&mut File::open(path)?)
}

#[cfg(test)]
pub(crate) fn move_file(
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
) -> io::Result<()> {
    move_with(&NativeIo, source, destination, expected)
}

#[cfg(test)]
fn move_with(
    ops: &impl MoveIo,
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
) -> io::Result<()> {
    let source_parents = super::path_parents::HeldParents::new(source)?;
    let destination_parents = super::path_parents::HeldParents::new(destination)?;
    move_bound(
        ops,
        source,
        destination,
        expected,
        None,
        &source_parents,
        &destination_parents,
    )
    .map(|_| ())
}

/// Returns the proof the file has at its destination, where `identity` follows it: exFAT
/// identifies a file by its entry in its folder.
pub(super) fn move_file_with_identity(
    source: &Path,
    destination: &Path,
    proof: &Proof,
    identity: &mut crate::models::transaction::HistoryFileIdentity,
    source_parents: &super::path_parents::HeldParents,
    destination_parents: &super::path_parents::HeldParents,
) -> io::Result<Proof> {
    let expected = match proof {
        Proof::Unread => return Err(move_identity_failure(source, false)),
        Proof::Hash(expected) => expected,
        Proof::Stamp(stamp) => {
            return move_stamped(
                source,
                destination,
                stamp,
                identity,
                source_parents,
                destination_parents,
            )
            .map(Proof::Stamp)
        }
    };
    move_bound(
        &NativeIo,
        source,
        destination,
        Some(expected),
        Some(identity),
        source_parents,
        destination_parents,
    )
    .map(Proof::Hash)
}

/// `identity`, as the file still held has it under its new name.
fn follow(identity: &mut crate::models::transaction::HistoryFileIdentity, file: &File) {
    match crate::models::transaction::HistoryFileIdentity::from_file(file) {
        Ok(renamed) => *identity = renamed,
        Err(error) => log::warn!("Identity of a moved file not read again: {error}"),
    }
}

/// Renames a file nothing wrote since `stamp`, without reading it.
fn move_stamped(
    source: &Path,
    destination: &Path,
    stamp: &FileStamp,
    identity: &mut crate::models::transaction::HistoryFileIdentity,
    source_parents: &super::path_parents::HeldParents,
    destination_parents: &super::path_parents::HeldParents,
) -> io::Result<FileStamp> {
    let source = source_parents.resolved_path(source)?;
    let destination = destination_parents.resolved_path(destination)?;
    let original = source_parents.open_file(&source)?;
    if !identity.matches(&original)? {
        return Err(super::file_copy::identity_changed(&source));
    }
    if FileStamp::of(&original)? != Some(*stamp) {
        return Err(changed_since(&source));
    }
    destination_parents.rename(&original, &source, &destination, false)?;
    follow(identity, &original);
    // Written during the rename, it keeps a stamp that proves nothing: the caller, which
    // must know the file has moved, then preserves it.
    Ok(stamp.renamed(&original).ok().flatten().unwrap_or(*stamp))
}

fn changed_since(source: &Path) -> io::Error {
    io::Error::other(format!(
        "Cannot move a file changed since the operation: {}",
        source.display()
    ))
}

fn move_bound(
    ops: &impl MoveIo,
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
    identity: Option<&mut crate::models::transaction::HistoryFileIdentity>,
    source_parents: &super::path_parents::HeldParents,
    destination_parents: &super::path_parents::HeldParents,
) -> io::Result<String> {
    move_bound_controlled(
        ops,
        source,
        destination,
        expected,
        identity,
        None,
        source_parents,
        destination_parents,
    )
}

pub(super) fn move_file_with_journal_identity(
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
    identity: &crate::models::transaction::HistoryMoveIdentity,
    source_parents: &super::path_parents::HeldParents,
    destination_parents: &super::path_parents::HeldParents,
) -> io::Result<String> {
    let mut captured = identity
        .snapshot()
        .ok_or_else(|| move_identity_failure(source, false))?;
    move_bound_controlled(
        &NativeIo,
        source,
        destination,
        expected,
        Some(&mut captured),
        Some(identity),
        source_parents,
        destination_parents,
    )
}

#[allow(clippy::too_many_arguments)]
fn move_bound_controlled(
    ops: &impl MoveIo,
    source: &Path,
    destination: &Path,
    expected: Option<&str>,
    mut identity: Option<&mut crate::models::transaction::HistoryFileIdentity>,
    journal_identity: Option<&crate::models::transaction::HistoryMoveIdentity>,
    source_parents: &super::path_parents::HeldParents,
    destination_parents: &super::path_parents::HeldParents,
) -> io::Result<String> {
    let source = source_parents.resolved_path(source)?;
    let destination = destination_parents.resolved_path(destination)?;
    let mut original = source_parents.open_file(&source)?;
    if let Some(identity) = &identity {
        if !identity.matches(&original)? {
            return Err(if journal_identity.is_some() {
                move_identity_failure(&source, true)
            } else {
                super::file_copy::identity_changed(&source)
            });
        }
    }
    let metadata = original.metadata()?;
    if !platform().is_ordinary_file(&original, &metadata) {
        return Err(io::Error::other(
            "History moves require an ordinary file, not a reparse point",
        ));
    }
    // Empty means the initial operation was a native move, without copied
    // content to verify. Identity was checked on the opened object above.
    let expected = expected.filter(|hash| !hash.is_empty());
    let native_attempted = journal_identity.is_some() && expected.is_none();
    if native_attempted {
        match ops.rename(&original, &source, &destination, destination_parents) {
            Ok(()) => {
                if let Some(identity) = &mut identity {
                    follow(identity, &original);
                }
                refresh_move_identity(journal_identity, &original, &destination);
                return Ok(String::new());
            }
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {}
            Err(error) => return Err(error),
        }
    }
    let original_hash = hash(&mut original)?;
    if expected.is_some_and(|expected| expected != original_hash) {
        return Err(changed_since(&source));
    }
    if !native_attempted {
        match ops.rename(&original, &source, &destination, destination_parents) {
            Ok(()) => {
                if let Some(identity) = &mut identity {
                    follow(identity, &original);
                }
                refresh_move_identity(journal_identity, &original, &destination);
                return Ok(original_hash);
            }
            Err(error)
                if error.kind() == io::ErrorKind::CrossesDevices
                    && (identity.is_none() || journal_identity.is_some()) => {}
            Err(error) => return Err(error),
        }
    }

    let written = super::copy_output::Output::new(destination_parents, &destination, false)?;
    let copied = ops.copy(
        &original,
        &source,
        written.path(),
        destination_parents.directory(),
        &mut |file| written.capture(file),
    )?;
    if copied != metadata.len() {
        return Err(io::Error::other("Incomplete history move copy"));
    }
    let mut output = written.open_verified()?;
    // Windows holds the source without write sharing since its hash: reading
    // it again could only find the same bytes.
    if hash(&mut output)? != original_hash
        || (!cfg!(target_os = "windows") && hash(&mut original)? != original_hash)
    {
        return Err(io::Error::other(
            "History move copy failed content verification",
        ));
    }
    written.settle_note()?;
    written.keep(destination_parents, &output, false)?;
    let folder = source_parents.directory();
    // None on a volume that gives none, which tells itself of a refusal.
    let moved = platform().file_identity(&original).ok();
    let removed = ops.remove(&original, &source).and_then(|()| {
        drop(original);
        let Some(moved) = moved else {
            return Ok(());
        };
        let Err(error) = platform().confirm_removal(folder, &source, moved) else {
            return Ok(());
        };
        // The new file may be the only one left: it goes only when the first is surely there.
        let named = platform().track_source_item(folder, &source);
        if named
            .and_then(|named| platform().file_identity(&named))
            .is_ok_and(|it| it == moved)
        {
            return Err(error);
        }
        log::warn!("Removal of {} not confirmed: {error}", source.display());
        Ok(())
    });
    if let Err(error) = removed {
        // The opened destination still belongs to this operation. On Windows its
        // handle prevents an external writer or path replacement until it closes,
        // just before a removal that holds it again by identity.
        let identity = crate::models::transaction::HistoryFileIdentity::from_file(&output);
        drop(output);
        let cleanup = identity.and_then(|identity| {
            let file =
                platform().open_copied_file(destination_parents.directory(), &destination)?;
            if !identity.matches(&file)? {
                return Err(super::file_copy::identity_changed(&destination));
            }
            platform().remove_copied_file(&file, &destination)
        });
        return match cleanup {
            Ok(()) => Err(error),
            Err(cleanup) => Err(io::Error::other(format!(
                "{error}; cannot remove published copy {}: {cleanup}",
                destination.display()
            ))),
        };
    }
    refresh_move_identity(journal_identity, &output, &destination);
    Ok(original_hash)
}

pub(super) fn move_identity_failure(path: &Path, changed: bool) -> io::Error {
    io::Error::other(crate::models::error::HistoryMoveFailure {
        issue: if changed {
            crate::models::error::HistoryMoveIssue::Changed
        } else {
            crate::models::error::HistoryMoveIssue::Unverified
        },
        detail: path.to_string_lossy().into_owned(),
    })
}

fn refresh_move_identity(
    identity: Option<&crate::models::transaction::HistoryMoveIdentity>,
    file: &File,
    path: &Path,
) {
    if let Some(identity) = identity {
        // Publication already succeeded: invalidate an unavailable proof and
        // preserve the completed effect for rollback, rather than report an
        // unrecorded failure after moving user data.
        if let Err(error) = identity.refresh_from_file(file) {
            log::warn!(
                "Move history identity unavailable for {}: {error}",
                path.display()
            );
        }
    }
}

#[cfg(test)]
#[path = "history_move/tests/tests.rs"]
mod tests;
