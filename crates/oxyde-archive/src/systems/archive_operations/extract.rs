use crate::platform::platform;
use crate::systems::archive_links::Left;
#[cfg(not(test))]
use crate::systems::archive_links::LinkPolicy;
use crate::systems::file_ops::{FileOperation, FileOperationManager, OpStatus};
#[cfg(not(test))]
use crate::systems::output_durability::Durability;
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
#[cfg(test)]
use std::io::{Read, Write};
use std::path::PathBuf;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub(in crate::systems) fn extract(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
) -> Result<(), String> {
    extract_within(op, sources, destination, ArchiveLimits::EXTRACTION)
}

/// Extracts under `limits`, which tests lower.
#[doc(hidden)]
pub fn extract_within(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    limits: ArchiveLimits,
) -> Result<(), String> {
    let (left, unverified) = crate::systems::archive_recovery::scope(|| {
        let extracted = FileOperationManager::with_room(op, || {
            let (sources, destination) = (sources.clone(), destination.clone());
            extract_with_limits(op, sources, destination, limits)
        })?;
        #[cfg(not(test))]
        if let Some(aside) = extracted.aside {
            let left = extracted.left.len() + op.lock().unwrap().sources_left_out().count();
            aside.bring(op, left)?;
        }
        let told = (extracted.left, extracted.unverified);
        FileOperationManager::archive_publication_finished(op);
        Ok::<_, String>(told)
    })?;
    // Told once the rest is published, which this summary keeps.
    let mut locked = op.lock().unwrap();
    locked.archived_left = left;
    locked.archive_unverified = unverified;
    locked.without_left_out()
}

pub(in crate::systems) fn extract_with_limits(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    limits: ArchiveLimits,
) -> Result<Extracted, String> {
    extract_prepared(op, sources, destination, limits, &mut || Ok(()))
}

/// What an extraction made.
pub(in crate::systems) struct Extracted {
    pub(in crate::systems) left: Vec<Left>,
    /// Nothing proves its files.
    pub(in crate::systems) unverified: bool,
    /// It is not at its place yet.
    #[cfg(not(test))]
    aside: Option<super::aside::Aside>,
}

/// Move the decoded member out of its private folder without replacing anything.
#[cfg(not(test))]
fn publish_stream_member(
    tree: &mut crate::systems::archive_owned_tree::OwnedTree,
    parents: &crate::systems::path_parents::HeldParents,
    name: &str,
) -> std::io::Result<PathBuf> {
    let inner = tree.path().join(name);
    let file = platform().open_file_for_move(&inner)?;
    #[cfg(target_os = "windows")]
    tree.verify_owned(&inner, &file)?;
    tree.release();
    let base = parents.resolved_directory().join(name);
    let (mut published, mut index) = super::free_archive_path(&base, 0);
    loop {
        match parents.rename(&file, &inner, &published, false) {
            Ok(()) => return Ok(published),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                (published, index) = super::free_archive_path(&base, index + 1);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(in crate::systems) fn extract_prepared(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    limits: ArchiveLimits,
    before_extract: &mut dyn FnMut() -> std::io::Result<()>,
) -> Result<Extracted, String> {
    let budget = ArchiveBudget::new(limits);
    let checkpoint = || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other);
    let source = sources.first().ok_or("Missing archive")?;
    let requested = destination.ok_or("Missing extraction destination")?;
    budget
        .checkpoint(&checkpoint)
        .map_err(|error| error.to_string())?;
    let parents = crate::systems::path_parents::HeldParents::new(source)
        .map_err(|error| error.to_string())?;
    let source = parents
        .resolved_path(source)
        .map_err(|error| error.to_string())?;
    // Keep the selected object stable across preparation, provenance reads,
    // pause/resume and the complete traversal. No later reopen by pathname.
    let file = platform()
        .open_archive_source(&source, false)
        .map_err(|error| error.to_string())?;
    before_extract().map_err(|error| error.to_string())?;
    #[cfg(not(test))]
    {
        let target_parents = crate::systems::path_parents::HeldParents::new(&requested)
            .map_err(|e| e.to_string())?;
        // A single compressed file is decoded into a hidden private folder, then
        // its only member is published beside the archive, as file managers do.
        let stream = match crate::utils::archive::ArchiveFormat::from_path(&source) {
            Some(crate::utils::archive::ArchiveFormat::Stream(_)) => Some(
                crate::utils::archive::stream_member_name(&source)
                    .ok_or("Invalid compressed file name")?,
            ),
            _ => None,
        };
        let place = match &stream {
            Some(name) => target_parents.resolved_directory().join(name),
            None => target_parents
                .resolved_path(&requested)
                .map_err(|e| e.to_string())?,
        };
        // The time the user takes to answer is not that of the extraction.
        let since = std::time::Instant::now();
        let aside = FileOperationManager::extracts_aside(op, &place, stream.is_none())?;
        budget.exclude_wait(since.elapsed());
        if aside {
            let (place, _) = super::free_archive_path(&place, 0);
            return super::aside::decode(op, (&source, file), &place, stream, &budget).map(
                |(aside, decoded)| Extracted {
                    left: decoded.left,
                    unverified: decoded.unverified,
                    aside: Some(aside),
                },
            );
        }
        let base = if stream.is_some() {
            target_parents
                .resolved_directory()
                .join(format!(".oxyde-extract-{}", uuid::Uuid::new_v4()))
        } else {
            place
        };
        let (mut target, mut index) = super::free_archive_path(&base, 0);
        let tracking = loop {
            match platform().create_journal_directory(
                target_parents.directory(),
                &target,
                stream.is_some(),
            ) {
                Ok(file) => break file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    checkpoint().map_err(|e| e.to_string())?;
                    (target, index) = super::free_archive_path(&base, index + 1);
                }
                Err(error) => return Err(error.to_string()),
            }
        };
        let mut tree =
            match crate::systems::archive_owned_tree::OwnedTree::created(&target, &tracking) {
                Ok(tree) => tree,
                // The cause is reported; a failed cleanup of the empty folder is only logged.
                Err(error) => {
                    let removed = platform().file_identity(&tracking).and_then(|identity| {
                        platform().remove_empty_operation_directory(
                            target_parents.directory(),
                            &target,
                            identity,
                        )
                    });
                    if let Err(cleanup) = removed {
                        log::warn!(
                            "Empty extraction folder kept at {}: {cleanup}",
                            target.display()
                        );
                    }
                    return Err(error.to_string());
                }
            };
        {
            let mut op = op.lock().unwrap();
            op.destination = Some(target);
            op.total_files = 0;
            op.total_bytes = 0;
            op.status = OpStatus::Running;
        }
        // The user keeps these files, a single member through a rename.
        let decoded = crate::systems::archive_io::decode(
            &source,
            file,
            &mut tree,
            None,
            &budget,
            Some(op),
            Durability::Kept,
            LinkPolicy::Create,
        )
        .map_err(|e| {
            FileOperationManager::stopped_by(op, target_parents.resolved_directory(), &e)
        })?;
        if let Some(name) = stream {
            let published = publish_stream_member(&mut tree, &target_parents, &name)
                .map_err(|e| e.to_string())?;
            op.lock().unwrap().destination = Some(published);
            // Dropping the tree removes the now empty private folder.
            return Ok(Extracted {
                left: Vec::new(),
                unverified: false,
                aside: None,
            });
        }
        tree.keep();
        Ok(Extracted {
            left: decoded.left,
            unverified: decoded.unverified,
            aside: None,
        })
    }
    #[cfg(test)]
    {
        let (mut target, mut index) = super::free_archive_path(&requested, 0);
        loop {
            match std::fs::create_dir(&target) {
                Ok(()) => break,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    (target, index) = super::free_archive_path(&requested, index + 1);
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        struct PendingDirectory(PathBuf);
        impl Drop for PendingDirectory {
            fn drop(&mut self) {
                if !self.0.as_os_str().is_empty() {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let mut guard = PendingDirectory(target.clone());
        let extraction_root = crate::utils::archive_security::ExtractionRoot::new(&target)
            .map_err(|error| error.to_string())?;
        let provenance = platform()
            .read_file_provenance(&source)
            .map_err(|error| error.to_string())?;
        {
            let mut locked = op.lock().unwrap();
            locked.destination = Some(target.clone());
            locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
                OpStatus::Paused
            } else {
                OpStatus::Running
            };
        }
        if source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
            budget
                .check_entry_count(archive.len())
                .map_err(|error| error.to_string())?;
            let mut total_bytes = 0u64;
            for index in 0..archive.len() {
                budget
                    .checkpoint(&checkpoint)
                    .map_err(|error| error.to_string())?;
                let entry = archive
                    .by_index_raw(index)
                    .map_err(|error| error.to_string())?;
                if entry
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
                {
                    return Err("Archive contains a symbolic link".into());
                }
                let name = entry.name().map_err(|error| error.to_string())?;
                budget
                    .entry(&name, if entry.is_dir() { 0 } else { entry.size() })
                    .map_err(|error| error.to_string())?;
                total_bytes = total_bytes
                    .checked_add(if entry.is_dir() { 0 } else { entry.size() })
                    .ok_or("Archive size overflow")?;
            }
            {
                let mut locked = op.lock().unwrap();
                locked.total_files = archive.len();
                locked.total_bytes = total_bytes;
            }
            let mut buffer = [0u8; 256 * 1024];
            for index in 0..archive.len() {
                budget
                    .checkpoint(&checkpoint)
                    .map_err(|error| error.to_string())?;
                let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
                let name = entry.name().map_err(|error| error.to_string())?;
                let destination = extraction_root
                    .destination(&name, entry.is_dir())
                    .map_err(|error| error.to_string())?;
                let output = &destination.path;
                op.lock().unwrap().current_file = Some(output.to_string_lossy().into_owned());
                if !entry.is_dir() {
                    let mut copied = 0u64;
                    let mut file = platform()
                        .create_archive_file(output)
                        .map_err(|error| error.to_string())?;
                    loop {
                        budget
                            .checkpoint(&checkpoint)
                            .map_err(|error| error.to_string())?;
                        let count = entry.read(&mut buffer).map_err(|error| error.to_string())?;
                        budget.check_time().map_err(|error| error.to_string())?;
                        if count == 0 {
                            break;
                        }
                        budget
                            .charge_written(count)
                            .map_err(|error| error.to_string())?;
                        file.write_all(&buffer[..count])
                            .map_err(|error| error.to_string())?;
                        copied += count as u64;
                        FileOperationManager::archive_progress(op, count as u64);
                    }
                    if copied != entry.size() {
                        return Err("Truncated ZIP member".into());
                    }
                    if let Some(data) = provenance.as_deref() {
                        platform()
                            .write_file_provenance(output, data)
                            .map_err(|error| error.to_string())?;
                    }
                }
                op.lock().unwrap().processed_files += 1;
            }
        } else {
            FileOperationManager::archive_checkpoint(op)?;
            crate::commands::archive::extract_open_archive_with_budget(
                &source,
                file,
                &target.to_string_lossy(),
                &checkpoint,
                &budget,
            )
            .map_err(|error| error.to_string())?;
            let mut locked = op.lock().unwrap();
            locked.total_files = 1;
            locked.processed_files = 1;
        }
        guard.0 = PathBuf::new();
        Ok(Extracted {
            left: Vec::new(),
            unverified: false,
        })
    }
}
