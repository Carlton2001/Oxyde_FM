#[cfg(test)]
use super::archive_iso_open::extract_iso;
#[cfg(test)]
pub(crate) use super::archive_iso_open::extract_iso_file_for_open;
#[cfg(test)]
pub(crate) use super::archive_seven_open::extract_seven_file_for_open;
#[cfg(test)]
pub(crate) use super::archive_tar_open::extract_tar_file_for_open;
use crate::models::{CommandError, FileEntry};
use crate::platform::platform;
#[cfg(not(test))]
use crate::systems::archive_index;
pub use crate::utils::archive::{is_archive, split_virtual_path, ArchiveFormat};
#[cfg(test)]
use crate::utils::archive_limits::ArchiveBudget;
#[cfg(test)]
use crate::utils::archive_limits::ArchiveLimits;
#[cfg(test)]
use crate::utils::archive_limits::BudgetReader;
#[cfg(not(test))]
use crate::utils::archive_listing_protocol::directory_entries;
use crate::utils::archive_security::relative_archive_path;
#[cfg(test)]
use crate::utils::archive_security::ExtractionRoot;
use crate::utils::path_security::validate_path;
#[cfg(test)]
use log::info;
#[cfg(test)]
use oxyde_archive_codec::commands::archive::{
    index_archive_contents_local, list_archive_contents_local,
};
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(test)]
use tar::Archive as TarArchive;
#[cfg(test)]
use zip::ZipArchive;

pub fn create_archive_directory_with_quality(
    path: &Path,
    quality: &str,
) -> Result<(), std::io::Error> {
    crate::systems::archive_workspace::create_directory(path, quality)
}

/// Checks the password remembered for `path` before the action it unlocks.
pub fn verify_archive_password(path: &Path) -> Result<(), CommandError> {
    verify_password(path, None, &|| Ok(()))
}

/// Like [`verify_archive_password`]; `patience` bounds the wait for the worker's slot, and
/// `checkpoint` stops the check.
pub(crate) fn verify_password(
    path: &Path,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    #[cfg(test)]
    {
        let _ = (patience, checkpoint);
        super::archive_verify::verify_file(
            path,
            File::open(path)?,
            crate::utils::archive_password::for_archive(path).as_ref(),
        )
    }
    #[cfg(not(test))]
    {
        let secret = crate::utils::archive_password::for_archive(path);
        // A split RAR is checked by listing it: RAR 5 refuses a wrong password there.
        let verified = if crate::utils::archive_volumes::is_rar_volume_set(path) {
            crate::systems::archive_volumes::index_rar_set(path, secret.as_ref(), checkpoint)
                .map(drop)
        } else if matches!(
            ArchiveFormat::from_path(path),
            Some(ArchiveFormat::Zip | ArchiveFormat::SevenZip | ArchiveFormat::Rar)
        ) {
            archive_index::checked(path, secret.as_ref(), || {
                platform().verify_archive_password(path, secret.as_ref(), patience, checkpoint)
            })
        } else {
            // The others have no password.
            Ok(())
        };
        // Names read without a password stay so when the members ask for one.
        verified.map_err(|error| match secret {
            Some(_) => refused(path, error),
            None => error,
        })
    }
}

/// A refused password also drops what an earlier one gave to read.
#[cfg(not(test))]
fn refused(path: &Path, error: CommandError) -> CommandError {
    use crate::models::error::ArchivePasswordFailure;
    if ArchivePasswordFailure::from_message(&error.to_string()).is_some() {
        archive_index::forget(path);
    }
    error
}

pub fn prepare_archive_file_for_open(path: &Path) -> Result<PathBuf, CommandError> {
    crate::systems::archive_workspace::external_file(path)
}

pub use crate::systems::archive_workspace::ExportedFile;
pub fn extract_archive_file_to(path: &Path, folder: &Path) -> Result<ExportedFile, CommandError> {
    crate::systems::archive_workspace::export_file(path, folder)
}

/// What an integration test sees of the kept indexes, whose stamp hides the rest.
#[doc(hidden)]
pub fn index_held_for_tests(path: &Path) -> bool {
    crate::systems::archive_index::holds(path)
}

/// Keep cache integration fixtures inside their owned test directory.
#[doc(hidden)]
pub fn with_archive_cache_base_for_tests<T>(base: &Path, run: impl FnOnce() -> T) -> T {
    crate::systems::archive_open_cache::with_test_base(base, run)
}

/// ZIP supports random access: validate the index, then decode only the requested file.
#[cfg(test)]
pub(crate) fn extract_zip_file_for_open(
    archive_path: &Path,
    internal: &str,
    target: &Path,
    limits: ArchiveLimits,
) -> Result<PathBuf, CommandError> {
    extract_zip_file_with_checkpoint(archive_path, internal, target, limits, &|| Ok(()))
}

#[cfg(test)]
fn extract_zip_file_with_checkpoint(
    archive_path: &Path,
    internal: &str,
    target: &Path,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<PathBuf, CommandError> {
    let requested = relative_archive_path(internal)?;
    if requested.as_os_str().is_empty() {
        return Err(CommandError::ArchiveError(
            "Archive item is not a file".into(),
        ));
    }
    let parents = crate::systems::path_parents::HeldParents::new(archive_path)?;
    let archive_path = parents.resolved_path(archive_path)?;
    let budget = ArchiveBudget::new(limits);
    let mut archive = ZipArchive::new(platform().open_archive_source(&archive_path, false)?)
        .map_err(|e| CommandError::ArchiveError(e.to_string()))?;
    budget.check_entry_count(archive.len())?;
    let mut selected = None;
    for index in 0..archive.len() {
        budget.checkpoint(checkpoint)?;
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| CommandError::ArchiveError(e.to_string()))?;
        let name = entry.name().map_err(io::Error::other)?;
        budget.entry(&name, 0)?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(CommandError::ArchiveError(
                "Archive links are not supported".into(),
            ));
        }
        if relative_archive_path(&name)? == requested {
            if selected.is_some() || entry.is_dir() {
                return Err(CommandError::ArchiveError("Ambiguous archive file".into()));
            }
            budget.declare_bytes(entry.size())?;
            selected = Some(index);
        }
    }
    let index =
        selected.ok_or_else(|| CommandError::ArchiveError("Archive file not found".into()))?;
    budget.checkpoint(checkpoint)?;
    let provenance = platform().read_file_provenance(&archive_path)?;
    let root = ExtractionRoot::new(target)?;
    let destination = root.destination(internal, false)?;
    let mut output = platform().create_archive_file(&destination.path)?;
    let mut entry = archive
        .by_index(index)
        .map_err(|e| CommandError::ArchiveError(e.to_string()))?;
    let size = entry.size();
    if budget.copy(&mut entry, &mut output, checkpoint)? != size {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Truncated ZIP member").into());
    }
    if let Some(data) = provenance.as_deref() {
        platform().write_file_provenance(&destination.path, data)?;
    }
    Ok(destination.path.clone())
}

pub fn list_archive_contents(
    archive_path: String,
    internal_path: String,
) -> Result<Vec<FileEntry>, CommandError> {
    list_archive_contents_checked(archive_path, internal_path, &|| Ok(()))
}

/// Like [`list_archive_contents`], given up as soon as `checkpoint` refuses.
pub fn list_archive_contents_checked(
    archive_path: String,
    internal_path: String,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    // Library unit fixtures exercise parser/operations locally: their executable
    // is Rust's test harness, not the headless app. Integration tests launch the
    // actual binary with the production Windows supervisor and protocol.
    #[cfg(test)]
    {
        checkpoint()?;
        let path = validate_path(&archive_path)?;
        crate::utils::archive_security::with_archive_source(&path, Some(&internal_path), |file| {
            list_archive_contents_local(
                &path,
                file,
                &internal_path,
                crate::utils::archive_password::for_archive(&path).as_ref(),
            )
        })
    }
    #[cfg(not(test))]
    {
        use crate::utils::archive_links::Resolved;
        use crate::utils::archive_listing_protocol::DIRECTORY_NOT_FOUND;
        let path = validate_path(&archive_path)?;
        relative_archive_path(&internal_path)?;
        let listed = list_folder(&path, &internal_path, checkpoint);
        let Err(CommandError::ArchiveError(error)) = &listed else {
            return listed;
        };
        if !error.contains(DIRECTORY_NOT_FOUND) {
            return listed;
        }
        // A path typed or remembered may go through a link: its folder is listed.
        match crate::systems::archive_follow::place(&path, &internal_path, checkpoint) {
            Ok(Resolved::Folder(folder)) => list_folder(&path, &folder, checkpoint),
            _ => {
                checkpoint()?;
                listed
            }
        }
    }
}

/// The direct children of the folder `internal` of `path`.
#[cfg(not(test))]
fn list_folder(
    path: &Path,
    internal: &str,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    checkpoint()?;
    let secret = crate::utils::archive_password::for_archive(path);
    if let Some(listed) = archive_index::folder(path, internal, secret.as_ref()) {
        return listed;
    }
    let reading = archive_index::Reading::begin(path, secret.as_ref());
    if crate::utils::archive_volumes::is_rar_volume_set(path) {
        let entries =
            crate::systems::archive_volumes::index_rar_set(path, secret.as_ref(), checkpoint)
                .map_err(|error| refused(path, error))?;
        if let Some(reading) = reading {
            reading.keep(&entries);
        }
        return directory_entries(path, internal, entries);
    }
    let listed = platform()
        .list_archive_directory(
            path,
            secret.as_ref(),
            internal,
            reading.is_some(),
            checkpoint,
        )
        .map_err(|error| refused(path, error))?;
    if let (Some(reading), Some(index)) = (reading, listed.index) {
        reading.keep_reply(index);
    }
    Ok(listed.entries)
}

/// Index through the confined listing worker or the split RAR broker, unless a kept index
/// answers. The checkpoint can interrupt admission, parsing and response validation.
pub fn index_archive_contents(
    path: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    index(path, false, None, checkpoint)
}

/// Like [`index_archive_contents`], for an archive the user is in: its index is kept.
/// `patience` bounds the wait for the worker's slot.
pub(crate) fn index_and_keep(
    path: &Path,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    index(path, true, patience, checkpoint)
}

fn index(
    path: &Path,
    keep: bool,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    #[cfg(test)]
    {
        let _ = (keep, patience);
        crate::utils::archive_security::with_archive_source(path, None, |file| {
            index_archive_contents_local(
                path,
                file,
                crate::utils::archive_password::for_archive(path).as_ref(),
                checkpoint,
            )
        })
    }
    #[cfg(not(test))]
    {
        checkpoint()?;
        let secret = crate::utils::archive_password::for_archive(path);
        if let Some(entries) = archive_index::whole(path, secret.as_ref()) {
            return Ok(entries);
        }
        let reading = keep
            .then(|| archive_index::Reading::begin(path, secret.as_ref()))
            .flatten();
        crate::utils::archive_mutation_test::checkpoint(
            crate::utils::archive_mutation_test::Stage::BeforeIndexWorker,
            path,
            path,
        )?;
        let entries = if crate::utils::archive_volumes::is_rar_volume_set(path) {
            crate::systems::archive_volumes::index_rar_set(path, secret.as_ref(), checkpoint)
        } else {
            platform().index_archive_contents(path, secret.as_ref(), patience, checkpoint)
        }
        .map_err(|error| refused(path, error))?;
        if let Some(reading) = reading {
            reading.keep(&entries);
        }
        Ok(entries)
    }
}

/// Every entry of an archive for the Viewer's tree, through the same confined
/// parser as search. Setting `cancelled` stops the parse at its next checkpoint.
pub fn index_archive_for_preview(
    path: &Path,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Vec<FileEntry>, CommandError> {
    index_and_keep(path, None, &|| {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Archive preview cancelled",
            ))
        } else {
            Ok(())
        }
    })
}

#[cfg(test)]
pub(crate) fn extract_archive_with_checkpoint(
    archive_path: String,
    target_dir: String,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    extract_archive_with_limits(
        archive_path,
        target_dir,
        checkpoint,
        ArchiveLimits::EXTRACTION,
    )
}

#[cfg(test)]
pub(crate) fn extract_archive_with_limits(
    archive_path: String,
    target_dir: String,
    checkpoint: &dyn Fn() -> io::Result<()>,
    limits: ArchiveLimits,
) -> Result<(), CommandError> {
    let budget = ArchiveBudget::new(limits);
    budget.checkpoint(checkpoint)?;
    let archive = validate_path(&archive_path)?;
    let parents = crate::systems::path_parents::HeldParents::new(&archive)?;
    let archive = parents.resolved_path(&archive)?;
    let file = platform().open_archive_source(&archive, false)?;
    extract_open_archive_with_budget(&archive, file, &target_dir, checkpoint, &budget)
}

/// Decode the opened source itself, without resolving its pathname again.
#[cfg(test)]
pub(crate) fn extract_open_archive_with_budget(
    path: &Path,
    file: File,
    target_dir: &str,
    checkpoint: &dyn Fn() -> io::Result<()>,
    budget: &ArchiveBudget,
) -> Result<(), CommandError> {
    budget.checkpoint(checkpoint)?;
    let format = ArchiveFormat::from_path(path).ok_or(CommandError::ArchiveError(
        "Unsupported archive format".to_string(),
    ))?;
    let target_buf = validate_path(target_dir)?;
    let target = target_buf.as_path();

    info!("Extracting {:?} to {:?}", path, target);

    if !target.exists() {
        fs::create_dir_all(target).map_err(|e| CommandError::IoError(e.to_string()))?;
    }
    let root = ExtractionRoot::new(target)?;
    let provenance = platform().read_file_provenance(path)?;

    match format {
        ArchiveFormat::Zip => {
            let mut archive =
                ZipArchive::new(file).map_err(|e| CommandError::ArchiveError(e.to_string()))?;
            budget.check_entry_count(archive.len())?;
            for index in 0..archive.len() {
                budget.checkpoint(checkpoint)?;
                let entry = archive
                    .by_index_raw(index)
                    .map_err(|e| CommandError::ArchiveError(e.to_string()))?;
                if entry
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
                {
                    return Err(CommandError::ArchiveError(
                        "Archive links are not supported".into(),
                    ));
                }
                let name = entry.name().map_err(io::Error::other)?;
                budget.entry(&name, if entry.is_dir() { 0 } else { entry.size() })?;
            }
            for index in 0..archive.len() {
                budget.checkpoint(checkpoint)?;
                let mut entry = archive
                    .by_index(index)
                    .map_err(|e| CommandError::ArchiveError(e.to_string()))?;
                let name = entry.name().map_err(io::Error::other)?;
                let destination = root.destination(&name, entry.is_dir())?;
                if !entry.is_dir() {
                    let mut output = platform().create_archive_file(&destination.path)?;
                    let size = entry.size();
                    if budget.copy(&mut entry, &mut output, checkpoint)? != size {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "Truncated ZIP member",
                        )
                        .into());
                    }
                    if let Some(data) = provenance.as_deref() {
                        platform().write_file_provenance(&destination.path, data)?;
                    }
                }
            }
        }
        ArchiveFormat::SevenZip => {
            decompress_seven_zip_with_checkpoint(
                file,
                &root,
                provenance.as_deref(),
                checkpoint,
                budget,
            )?;
        }
        format if format.is_tar() => {
            let reader: Box<dyn io::Read> = match format.tar_codec() {
                Some(codec) => crate::utils::archive_codec::decoder(codec, file)?,
                None => Box::new(file),
            };
            let mut archive = TarArchive::new(BudgetReader {
                reader,
                checkpoint,
                budget,
            });
            for entry in crate::utils::tar_members::members(archive.entries()?) {
                let mut entry = entry?;
                budget.checkpoint(checkpoint)?;
                let Some(directory) = crate::utils::tar_members::directory(&mut entry)? else {
                    return Err(CommandError::ArchiveError(
                        "Archive links and special files are not supported".into(),
                    ));
                };
                let name = entry
                    .path()?
                    .to_str()
                    .ok_or_else(|| {
                        CommandError::ArchiveError("Invalid archive entry encoding".into())
                    })?
                    .to_owned();
                budget.entry(&name, if directory { 0 } else { entry.size() })?;
                let destination = root.destination(&name, directory)?;
                if !directory {
                    let mut output = platform().create_archive_file(&destination.path)?;
                    budget.copy(&mut entry, &mut output, checkpoint)?;
                    if let Some(data) = provenance.as_deref() {
                        platform().write_file_provenance(&destination.path, data)?;
                    }
                    if let Ok(seconds) = entry.header().mtime() {
                        if let Some(modified) = std::time::UNIX_EPOCH
                            .checked_add(std::time::Duration::from_secs(seconds))
                        {
                            let times = fs::FileTimes::new().set_modified(modified);
                            oxyde_core::utils::file_dates::apply(&output, times)?;
                        }
                    }
                }
            }
        }
        ArchiveFormat::Iso => {
            extract_iso(file, &root, provenance.as_deref(), checkpoint, budget)?;
        }
        ArchiveFormat::Stream(_) => {
            return Err(CommandError::ArchiveError(
                "Compressed files are extracted through the broker".to_string(),
            ));
        }
        _ => {
            return Err(CommandError::ArchiveError(
                "Rar extraction requires external tools (like 7-Zip or WinRAR).".to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
fn decompress_seven_zip_with_checkpoint(
    file: File,
    root: &ExtractionRoot,
    provenance: Option<&[u8]>,
    checkpoint: &dyn Fn() -> io::Result<()>,
    budget: &ArchiveBudget,
) -> Result<(), CommandError> {
    let mut seven = super::archive_seven_open::checked_reader(file, budget, checkpoint)?;
    budget.check_entry_count(seven.archive().files.len())?;
    for entry in &seven.archive().files {
        budget.checkpoint(checkpoint)?;
        super::archive_seven_open::validate_entry_type(entry)?;
        budget.entry(
            entry.name(),
            if entry.is_directory() {
                0
            } else {
                entry.size()
            },
        )?;
    }
    seven.set_thread_count(1);
    seven
        .for_each_entries(|entry, reader| {
            budget.checkpoint(checkpoint)?;
            let destination = root.destination(entry.name(), entry.is_directory())?;
            if !entry.is_directory() {
                let mut output = platform().create_archive_file(&destination.path)?;
                budget.copy(reader, &mut output, checkpoint)?;
                if let Some(data) = provenance {
                    platform().write_file_provenance(&destination.path, data)?;
                }
                let mut times = fs::FileTimes::new();
                if entry.has_last_modified_date {
                    times = times.set_modified(entry.last_modified_date().into());
                }
                if entry.has_access_date {
                    times = times.set_accessed(entry.access_date().into());
                }
                oxyde_core::utils::file_dates::apply(&output, times)?;
            }
            Ok(true)
        })
        .map_err(super::archive_seven_open::archive_error)
}

#[cfg(test)]
fn safe_seven_zip_destination(root: &Path, name: &str) -> io::Result<PathBuf> {
    Ok(ExtractionRoot::new(root)?.destination(name, false)?.path)
}

#[cfg(test)]
#[path = "archive/tests/archive_tests.rs"]
mod archive_tests;

#[cfg(test)]
#[path = "../../../oxyde-integration-tests/tests/support/iso.rs"]
mod iso;
#[cfg(test)]
pub(crate) use iso::iso_fixture as test_iso_image;

#[cfg(test)]
#[path = "archive/tests/disk_image_tests.rs"]
mod disk_image_tests;
