//! Copy a file into a new output, verified by re-reading it, then kept.
use super::copy_diagnostics::{Phase, Timer};
use super::copy_durability::Pending;
use super::history_move::Proof;
use super::source_reading::{Compare, Reading, SourceRead};
use crate::models::content::{CopiedContent, FileStamp};
use crate::platform::{platform, Transferred};
use std::io;
use std::path::Path;

pub fn copy(
    source: &Path,
    destination: &Path,
    replace: bool,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<String> {
    match copy_with_source(source, destination, replace, None, progress)?.content {
        CopiedContent::Hash(hash) => Ok(hash),
        CopiedContent::Shared(_) => Err(io::Error::other("Copy was not read back")),
    }
}

/// Copies a source again, still as `expected` recorded it. Returns what proves the new copy,
/// whose flush is left to `pending`.
pub(crate) fn copy_verified(
    source: &Path,
    destination: &Path,
    expected: &CopiedContent,
    pending: &Pending,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<(
    CopiedContent,
    Option<crate::models::transaction::HistoryFileIdentity>,
)> {
    copy_verified_with_checkpoint(
        source,
        destination,
        expected,
        pending,
        &mut || Ok(()),
        progress,
    )
}

fn copy_verified_with_checkpoint(
    source: &Path,
    destination: &Path,
    expected: &CopiedContent,
    pending: &Pending,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<(
    CopiedContent,
    Option<crate::models::transaction::HistoryFileIdentity>,
)> {
    let source_parents = super::path_parents::HeldParents::new(source)?;
    let resolved = source_parents.resolved_path(source)?;
    // Read access only: Copy must not require DELETE permission on its source.
    // Windows keeps this ordinary file unchanged through hashing and publication.
    let mut original = platform().open_archive_source(&resolved, false)?;
    let (unchanged, compare) = match expected {
        CopiedContent::Hash(expected) => (
            super::history_move::hash_with(&mut original, &mut || progress(0))? == *expected,
            Compare::No,
        ),
        CopiedContent::Shared(shared) => (
            FileStamp::of(&original)? == Some(shared.source),
            Compare::Copy,
        ),
    };
    if !unchanged {
        return Err(history_source_changed(source));
    }
    checkpoint()?;
    let destination_parents = super::path_parents::HeldParents::new(destination)?;
    let deferral = super::copy_durability::defer();
    let output = copy_with_parents_checked(
        &resolved,
        destination,
        false,
        Some(&original),
        Some(&source_parents),
        Some(expected),
        destination_parents,
        progress,
        None,
        false,
        compare,
    )?;
    let identity = crate::models::transaction::HistoryFileIdentity::from_file(&output.file)
        .map_err(|error| {
            log::warn!(
                "Redo copy identity unavailable for {}: {error}",
                destination.display()
            )
        })
        .ok();
    if deferral.left() {
        if let Err(error) = pending.record(&output.file) {
            let CopiedFile { file, content, .. } = output;
            drop(file);
            if let Err(cleanup) = remove_copied_output(destination, &content, identity) {
                log::warn!("Redone copy left without its flush: {cleanup}");
            }
            return Err(error);
        }
    }
    Ok((output.content, identity))
}

pub(super) fn identity_changed(path: &Path) -> io::Error {
    io::Error::other(crate::models::error::HistoryIdentityFailure {
        issue: crate::models::error::HistoryIdentityIssue::Changed,
        path: path.to_string_lossy().into_owned(),
    })
}

fn history_source_changed(source: &Path) -> io::Error {
    io::Error::other(crate::models::error::HistoryCopyFailure {
        issue: crate::models::error::HistoryCopyIssue::SourceChanged,
        path: source.to_string_lossy().into_owned(),
    })
}

/// Copies `source` into a new output for `destination`: the file itself, created
/// exclusively, or a temporary beside it for a replacement. A temporary name already
/// taken is drawn again. With `verify_early`, its verification may start while the main
/// stream is written; `reading` follows the same bytes in the source.
#[allow(clippy::too_many_arguments)]
fn write_output(
    source: &Path,
    destination: &Path,
    replace: bool,
    held_source: Option<&std::fs::File>,
    parents: &super::path_parents::HeldParents,
    verify_early: bool,
    reading: Option<&Reading<'_>>,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<(super::copy_output::Output, Transferred)> {
    let mut attempt = 1;
    loop {
        let output = super::copy_output::Output::new(parents, destination, replace)?;
        let native_timer = Timer::start(Phase::Native);
        let result = platform().copy_file_observed(
            source,
            output.path(),
            held_source,
            parents.directory(),
            &mut |file| output.capture(file),
            &mut |file, bytes, size| {
                if verify_early {
                    output.verify_early(file, bytes, size);
                }
                if let Some(reading) = reading {
                    reading.advance(bytes, size);
                }
            },
            progress,
        );
        drop(native_timer);
        match result {
            Ok(transferred) => return Ok((output, transferred)),
            Err(error)
                if replace
                    && error.kind() == io::ErrorKind::AlreadyExists
                    && !output.captured()
                    && attempt < super::copy_output::TEMPORARY_ATTEMPTS =>
            {
                attempt += 1;
            }
            Err(error) => {
                // The output's cleanup may fail in turn and hide this cause.
                log::warn!("Copy to {} failed: {error}", output.path().display());
                return Err(error);
            }
        }
    }
}

pub(super) struct CopiedFile {
    pub file: std::fs::File,
    pub content: CopiedContent,
    /// The source's own content, when it was compared and did not change meanwhile.
    pub source: Option<SourceRead>,
    /// The resolved name it was published under.
    pub(super) path: std::path::PathBuf,
    pub(super) _parents: super::path_parents::HeldParents,
}

impl CopiedFile {
    /// Whether its name still leads to it, which is what the user would find.
    pub(super) fn at_its_destination(&self) -> io::Result<bool> {
        platform().leads_to(&self.path, &self.file)
    }
    /// Makes the name it took over the file it replaced durable.
    pub(super) fn sync_name(&self) -> io::Result<()> {
        platform().sync_name(&self.file, self._parents.directory())
    }
}

pub(super) fn copy_with_source(
    source: &Path,
    destination: &Path,
    replace: bool,
    held_source: Option<&std::fs::File>,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<CopiedFile> {
    let destination_parents = super::path_parents::HeldParents::new(destination)?;
    copy_with_parents(
        source,
        destination,
        replace,
        held_source,
        destination_parents,
        progress,
    )
}

pub(super) fn copy_with_parents(
    source: &Path,
    destination: &Path,
    replace: bool,
    held_source: Option<&std::fs::File>,
    destination_parents: super::path_parents::HeldParents,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<CopiedFile> {
    copy_with_parents_observed(
        source,
        destination,
        replace,
        held_source,
        None,
        destination_parents,
        progress,
        None,
        false,
        Compare::No,
    )
}
/// `source_parents`, when given, already holds the parents of `source`, which
/// is then their resolved path: they are not opened again for each file. With
/// `shared_output`, the kept output is held by a handle other readers share, read in
/// order (archive moves compress it later); otherwise it may be the creation handle,
/// which shares nothing and reads only by position. The held source is read back as
/// `compare` asks.
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_with_parents_observed(
    source: &Path,
    destination: &Path,
    replace: bool,
    held_source: Option<&std::fs::File>,
    source_parents: Option<&super::path_parents::HeldParents>,
    destination_parents: super::path_parents::HeldParents,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
    before_replace: Option<&mut dyn FnMut() -> io::Result<bool>>,
    shared_output: bool,
    compare: Compare,
) -> io::Result<CopiedFile> {
    copy_with_parents_checked(
        source,
        destination,
        replace,
        held_source,
        source_parents,
        None,
        destination_parents,
        progress,
        before_replace,
        shared_output,
        compare,
    )
}

#[allow(clippy::too_many_arguments)]
fn copy_with_parents_checked(
    source: &Path,
    destination: &Path,
    replace: bool,
    held_source: Option<&std::fs::File>,
    source_parents: Option<&super::path_parents::HeldParents>,
    expected: Option<&CopiedContent>,
    destination_parents: super::path_parents::HeldParents,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
    before_replace: Option<&mut dyn FnMut() -> io::Result<bool>>,
    shared_output: bool,
    compare: Compare,
) -> io::Result<CopiedFile> {
    let mut timing = super::copy_diagnostics::FileTiming::start(source, destination);
    let parents_timer = Timer::start(Phase::Parents);
    let held_parents = match source_parents {
        Some(_) => None,
        None => Some(super::path_parents::HeldParents::new(source)?),
    };
    let source = match &held_parents {
        Some(parents) => parents.resolved_path(source)?,
        None => source.to_path_buf(),
    };
    let destination = destination_parents.resolved_path(destination)?;
    drop(parents_timer);
    let checks_timer = Timer::start(Phase::Checks);
    progress(0)?;
    if replace {
        check_replacement(destination_parents.directory(), &destination)?;
    }
    drop(checks_timer);
    let reading = Reading::start(held_source, compare)?;
    // Before the copy reads it: a verification that follows the copy may touch the date
    // the output was given.
    let source_accessed = held_source.and_then(|source| source.metadata().ok()?.accessed().ok());
    let (written, transferred) = write_output(
        &source,
        &destination,
        replace,
        held_source,
        &destination_parents,
        !shared_output,
        reading.as_ref(),
        progress,
    )?;
    let writer = if shared_output {
        None
    } else {
        written.verified_writer()?
    };
    let output = match writer {
        Some(writer) => writer,
        None => {
            written.settle_flush()?;
            written.open_verified()?
        }
    };
    // Still there only when the output is read through its creation handle.
    let early = written.take_early();
    let metadata = output.metadata()?;
    timing.bytes = metadata.len();
    let hash_timer = super::copy_diagnostics::Timer::start(super::copy_diagnostics::Phase::Hash);
    let verifying = super::copy_stages::enter(super::copy_stages::CopyStage::Verifying);
    let length = metadata.len();
    let mut check = || progress(length);
    let accessed = match (&early, source_accessed) {
        (Some(_), Some(accessed)) => Ok(accessed),
        _ => metadata.accessed(),
    };
    let shared = match (&reading, transferred) {
        (Some(reading), Transferred::Shared) => reading.shared_with(&output)?,
        _ => None,
    };
    let (content, source_read) = match shared {
        Some(shared) => {
            drop(verifying);
            super::copy_stages::verified(length);
            (CopiedContent::Shared(shared), None)
        }
        None => {
            let verified = match early {
                Some(early) => early.finish(length, &mut check)?,
                None => None,
            };
            let verified = match verified {
                Some(verified) => verified,
                None => {
                    let beside = match (&reading, transferred) {
                        (Some(reading), Transferred::Bytes) => reading.beside(length),
                        _ => None,
                    };
                    super::copy_hash::hash_beside(&output, beside.as_ref(), &mut check)?
                }
            };
            // The stage shown for a move is then its source's.
            let verifying = (compare != Compare::Move).then_some(verifying);
            let source_read = match (reading, transferred) {
                (None, _) => None,
                (Some(reading), Transferred::Shared) => reading.shared(&verified.hash)?,
                (Some(reading), Transferred::Bytes) => {
                    reading.compare(&output, &verified, &mut check)?
                }
            };
            drop(verifying);
            (CopiedContent::Hash(verified.hash), source_read)
        }
    };
    drop(hash_timer);
    // A shared copy was not read, and setting a date would move its change time.
    if matches!(content, CopiedContent::Hash(_)) {
        if let Err(error) =
            accessed.and_then(|accessed| platform().restore_access_date(&output, accessed))
        {
            log::warn!(
                "Access date not kept for {}: {error}",
                destination.display()
            );
        }
    }
    let checks_timer = Timer::start(Phase::Checks);
    let as_expected = match (expected, held_source) {
        (None, _) => true,
        (Some(CopiedContent::Shared(shared)), Some(held)) => {
            FileStamp::of(held)? == Some(shared.source)
        }
        (Some(expected), _) => *expected == content,
    };
    if !as_expected {
        // Not kept: unexpected bytes are removed with the output.
        return Err(history_source_changed(&source));
    }
    let exclusive = if replace {
        if let Some(before_replace) = before_replace {
            before_replace()?
        } else {
            false
        }
    } else {
        false
    };
    if replace && !exclusive {
        check_replacement(destination_parents.directory(), &destination)?;
    }
    drop(checks_timer);
    let publish_timer =
        super::copy_diagnostics::Timer::start(super::copy_diagnostics::Phase::Publish);
    written.keep(&destination_parents, &output, replace && !exclusive)?;
    let renamed = written.path() != destination;
    let output = renamed
        .then(|| platform().reopened_item(destination_parents.directory(), &destination))
        .flatten()
        .unwrap_or(output);
    drop(publish_timer);
    timing.published = true;
    Ok(CopiedFile {
        file: output,
        content,
        source: source_read,
        path: destination,
        _parents: destination_parents,
    })
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn remove_verified_output(path: &Path, expected: &str) -> io::Result<()> {
    let parents = super::path_parents::HeldParents::new(path)?;
    remove_verified_output_checked(path, &Proof::Hash(expected.into()), &parents, None)
}

pub(crate) fn remove_verified_output_identity(
    path: &Path,
    expected: &str,
    identity: Option<crate::models::transaction::HistoryFileIdentity>,
) -> io::Result<()> {
    remove_copied_output(path, &CopiedContent::Hash(expected.into()), identity)
}

pub(crate) fn remove_copied_output(
    path: &Path,
    content: &CopiedContent,
    identity: Option<crate::models::transaction::HistoryFileIdentity>,
) -> io::Result<()> {
    let proof = match content {
        CopiedContent::Hash(hash) => Proof::Hash(hash.clone()),
        CopiedContent::Shared(shared) => Proof::Stamp(shared.copy),
    };
    // Redo rollback must retain an output if its identity could not be captured.
    let identity = identity.ok_or_else(|| {
        io::Error::other(crate::models::error::HistoryIdentityFailure {
            issue: crate::models::error::HistoryIdentityIssue::Unverified,
            path: path.to_string_lossy().into_owned(),
        })
    })?;
    let parents = super::path_parents::HeldParents::new(path)?;
    remove_verified_output_checked(path, &proof, &parents, Some(identity))
}

pub(super) fn remove_verified_output_checked(
    path: &Path,
    expected: &Proof,
    parents: &super::path_parents::HeldParents,
    identity: Option<crate::models::transaction::HistoryFileIdentity>,
) -> io::Result<()> {
    let resolved = parents.resolved_path(path)?;
    let mut file = platform().open_copied_file(parents.directory(), &resolved)?;
    if let Some(identity) = identity {
        if !identity.matches(&file)? {
            return Err(identity_changed(path));
        }
    }
    let metadata = file.metadata()?;
    if !platform().is_ordinary_file(&file, &metadata) || !expected.holds(&mut file)? {
        return Err(io::Error::other(format!(
            "Copied output changed: {}",
            path.display()
        )));
    }
    platform().remove_copied_file(&file, &resolved)
}

/// Whether `path`, in the held folder `parent`, may be replaced. A read-only file is as any
/// other: the user agreed, as Explorer and Nautilus take it.
pub(super) fn check_replacement(parent: &std::fs::File, path: &Path) -> io::Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        // Removed since the conflict was answered: there is nothing left to replace, and
        // the publication creates the file instead of ending the whole operation.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let served = || -> io::Result<bool> {
        let file = platform().track_source_item(parent, path)?;
        Ok(platform().is_ordinary_file(&file, &file.metadata()?))
    };
    if !metadata.is_file() || (platform().file_attributes(&metadata, "").2 && !served()?) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            crate::models::error::COPY_TARGET_NOT_REPLACEABLE,
        ));
    }
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
#[path = "file_copy/tests/scenarios.rs"]
mod tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "file_copy/tests/creation_handle.rs"]
mod creation_handle_tests;
