//! Navigation and search on the caller's open source.
use crate::models::{file_entry::FileEntry, CommandError};
use oxyde_archive_protocol::utils::{
    archive_limits::ArchiveLimits,
    archive_listing_protocol::{directory_entries, DIRECTORY_NOT_FOUND},
    archive_password::ArchiveSecret,
    archive_security::relative_archive_path,
};
use oxyde_core::utils::archive::ArchiveFormat;
use std::{collections::HashSet, fs::File, io, path::Path};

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

fn virtual_entry_path(archive: &Path, internal: &str, name: &str) -> Result<String, CommandError> {
    let mut path = archive.to_path_buf();
    path.push(relative_archive_path(internal)?);
    path.push(relative_archive_path(name)?);
    Ok(path.to_string_lossy().into_owned())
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
    let mut entries = Vec::new();
    let archive_origin = std::sync::Arc::new(path.to_path_buf());
    let normalized = relative_archive_path(internal_prefix)?
        .to_string_lossy()
        .replace('\\', "/");
    let prefix = if normalized.is_empty() {
        "".to_string()
    } else {
        format!("{normalized}/")
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut found = normalized.is_empty();

    // Listing needs only the 7z header; do not decompress every file while navigating.
    for entry in super::archive_seven_open::indexed_file(
        path,
        file,
        secret,
        ArchiveLimits::LISTING,
        &|| Ok(()),
    )? {
        let name = Path::new(&entry.path)
            .strip_prefix(path)
            .map_err(|_| CommandError::ArchiveError("Invalid archive entry path".into()))?
            .to_string_lossy()
            .replace('\\', "/");
        found |= name == normalized || name.starts_with(&prefix);
        if name.starts_with(&prefix) && name != prefix {
            let relative = &name[prefix.len()..];
            let parts: Vec<&str> = relative
                .split('/')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            if !parts.is_empty() {
                let entry_name = parts[0].to_string();
                if !seen.contains(&entry_name) {
                    seen.insert(entry_name.clone());
                    let is_dir = entry.is_dir || parts.len() > 1;
                    entries.push(FileEntry {
                        native_kind: None,
                        created: None,
                        content_stamp: None,
                        archive_path: Some(archive_origin.clone()),
                        name: entry_name.clone(),
                        path: virtual_entry_path(path, internal_prefix, &entry_name)?,
                        is_dir,
                        is_hidden: false,
                        is_system: false,
                        is_symlink: false,
                        is_broken_link: false,
                        is_junction: false,
                        is_cloud_placeholder: false,
                        cloud_status: None,
                        size: if is_dir { 0 } else { entry.size },
                        is_calculated: false,
                        folders_count: None,
                        files_count: None,
                        modified: 0,
                        original_path: None,
                        network_details: None,
                        deleted_time: None,
                        mode: None,
                        duplicate: None,
                    });
                }
            }
        }
    }
    if !found {
        return Err(CommandError::ArchiveError(DIRECTORY_NOT_FOUND.into()));
    }

    Ok(entries)
}

#[cfg(test)]
#[path = "archive/tests/archive_tests.rs"]
mod archive_tests;
