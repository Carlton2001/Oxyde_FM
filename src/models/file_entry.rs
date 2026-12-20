use crate::models::CommandError;
pub use oxyde_core::models::file_entry::*;
use std::path::Path;
use std::time::SystemTime;

pub fn get_file_entry_from_path(path: &Path) -> Result<FileEntry, CommandError> {
    // Use symlink_metadata to get attributes of the link itself (e.g. Hidden/System on 'Documents and Settings')
    let metadata =
        std::fs::symlink_metadata(path).map_err(|e| CommandError::IoError(e.to_string()))?;
    Ok(file_entry_from_metadata(path, &metadata))
}

pub(crate) fn file_entry_from_metadata(path: &Path, metadata: &std::fs::Metadata) -> FileEntry {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let modified = metadata
        .modified()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let (is_hidden, is_system, is_reparse_point) =
        crate::utils::get_file_attributes(metadata, &name);

    let is_symlink = metadata.file_type().is_symlink();

    // For is_dir, we want to know if it behaves like a directory.
    // On Windows, a Junction/SymlinkDir has the Directory attribute in its symlink_metadata too.
    // Unix describes the link itself: follow it, so that a link to a folder opens like one
    // and a link to a file shows that file's size. A broken link stays a plain link.
    #[cfg(not(target_os = "windows"))]
    let target = is_symlink.then(|| std::fs::metadata(path).ok()).flatten();
    #[cfg(target_os = "windows")]
    let target: Option<std::fs::Metadata> = None;
    let is_dir = target
        .as_ref()
        .map_or(metadata.is_dir(), std::fs::Metadata::is_dir)
        || is_directory_link(metadata, is_reparse_point);

    // Junctions and directory symlinks are name-surrogate reparse points, which std
    // reports as symlinks. Other reparse tags mark ordinary folders that Explorer
    // opens and measures: the OneDrive root and other cloud sync roots, deduplicated
    // or WCI folders. Calling them junctions kept them out of size calculations.
    let is_junction = is_symlink && is_directory_link(metadata, is_reparse_point);

    // Retrieve size: if it's a file, get len. If symlink/junction, size is usually 0/irrelevant for listing.
    let size = if is_dir {
        0
    } else {
        target.as_ref().unwrap_or(metadata).len()
    };

    FileEntry {
        native_kind: None,
        created: metadata
            .created()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .and_then(|duration| duration.as_millis().try_into().ok()),
        content_stamp: FileStamp::for_entry(path, metadata),
        archive_path: None,
        name,
        path: crate::utils::path_text::encode(path),
        is_dir,
        is_hidden,
        is_system,
        is_symlink,
        is_broken_link: is_symlink && cfg!(not(target_os = "windows")) && target.is_none(),
        is_junction,
        is_cloud_placeholder: is_cloud_placeholder(metadata),
        cloud_status: None,
        size,
        folders_count: None,
        files_count: None,
        modified,
        is_calculated: false,
        original_path: None,
        network_details: None,
        deleted_time: None,
        mode: unix_mode(target.as_ref().unwrap_or(metadata)),
    }
}

#[cfg(test)]
#[path = "file_entry/tests/content_stamps.rs"]
mod content_stamp_tests;
#[cfg(test)]
#[path = "file_entry/tests/listing_metadata.rs"]
mod listing_metadata_tests;

#[cfg(test)]
#[path = "file_entry/tests/cloud_placeholders.rs"]
mod cloud_placeholder_tests;
