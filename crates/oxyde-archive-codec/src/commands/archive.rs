//! Navigation and search on the caller's open source.
use crate::models::{file_entry::FileEntry, CommandError};
use oxyde_archive_protocol::utils::{
    archive_limits::ArchiveLimits, archive_listing_protocol::directory_entries,
    archive_password::ArchiveSecret, archive_security::relative_archive_path,
};
use oxyde_core::utils::archive::ArchiveFormat;
use std::{fs::File, io, path::Path};

/// Parse the supplied source under its logical name.
pub fn list_archive_contents_local(
    path: &Path,
    file: File,
    internal_path: &str,
    secret: Option<&ArchiveSecret>,
) -> Result<Vec<FileEntry>, CommandError> {
    relative_archive_path(internal_path)?;
    let format = ArchiveFormat::from_path(path).ok_or(CommandError::ArchiveError(
        "Unsupported archive format".to_string(),
    ))?;

    match format {
        ArchiveFormat::SevenZip => list_seven_zip(path, file, internal_path, secret),
        format
            if matches!(
                format,
                ArchiveFormat::Zip | ArchiveFormat::Rar | ArchiveFormat::Stream(_)
            ) || format.is_tar() =>
        {
            list_indexed_metadata(path, file, internal_path, secret)
        }
        ArchiveFormat::Iso => super::archive_iso_open::list_iso_file(path, file, internal_path),
        _ => Err(CommandError::ArchiveError(
            "Unsupported archive format".to_string(),
        )),
    }
}

pub fn index_archive_contents_local(
    path: &Path,
    file: File,
    secret: Option<&ArchiveSecret>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    match ArchiveFormat::from_path(path) {
        Some(format)
            if matches!(
                format,
                ArchiveFormat::Zip | ArchiveFormat::Rar | ArchiveFormat::Stream(_)
            ) || format.is_tar() =>
        {
            super::archive_metadata::indexed_file(
                path,
                file,
                secret,
                ArchiveLimits::LISTING,
                checkpoint,
            )
        }
        Some(ArchiveFormat::SevenZip) => super::archive_seven_open::indexed_file(
            path,
            file,
            secret,
            ArchiveLimits::LISTING,
            checkpoint,
        ),
        Some(ArchiveFormat::Iso) => super::archive_iso_open::indexed_file(path, file, checkpoint),
        _ => Err(CommandError::ArchiveError(
            "Unsupported archive search format".into(),
        )),
    }
}

fn list_indexed_metadata(
    path: &Path,
    file: File,
    internal_prefix: &str,
    secret: Option<&ArchiveSecret>,
) -> Result<Vec<FileEntry>, CommandError> {
    directory_entries(
        path,
        internal_prefix,
        super::archive_metadata::indexed_file(path, file, secret, ArchiveLimits::LISTING, &|| {
            Ok(())
        })?,
    )
}

fn list_seven_zip(
    path: &Path,
    file: File,
    internal_prefix: &str,
    secret: Option<&ArchiveSecret>,
) -> Result<Vec<FileEntry>, CommandError> {
    // Only the 7z header: navigating decompresses nothing.
    directory_entries(
        path,
        internal_prefix,
        super::archive_seven_open::indexed_file(
            path,
            file,
            secret,
            ArchiveLimits::LISTING,
            &|| Ok(()),
        )?,
    )
}

#[cfg(test)]
#[path = "archive/tests/archive_tests.rs"]
mod archive_tests;
