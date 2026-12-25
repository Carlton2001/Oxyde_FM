//! What a finished search found, read again without searching: any file operation asks its
//! list anew, and walking a whole drive for each would never end.
use super::{found_entry, Indexer};
use crate::models::{FileEntry, FileStamp};
use crate::utils::{path_text, visibility::WalkAttributes};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// An archive holding entries found.
enum Archive {
    AsFound,
    Gone,
    /// Written since: what it holds now, by path.
    Changed(HashMap<String, FileEntry>),
}

/// Reads `found` again, in its order, without what is gone. The criteria are not checked
/// again: a file edited since stays, as it is now. An archive is only listed again when it is
/// not as `archives` tells it was when the search read it. `None` once cancelled. Blocking.
pub fn read_again(
    root: &Path,
    found: &[FileEntry],
    archives: &HashMap<PathBuf, FileStamp>,
    cancel: &AtomicBool,
) -> Option<Vec<FileEntry>> {
    let index = crate::commands::archive::index_archive_contents;
    read_again_with_indexer(root, found, archives, cancel, &index)
}

fn read_again_with_indexer(
    root: &Path,
    found: &[FileEntry],
    archives: &HashMap<PathBuf, FileStamp>,
    cancel: &AtomicBool,
    index: &Indexer<'_>,
) -> Option<Vec<FileEntry>> {
    let mut holding: HashMap<&Path, Archive> = HashMap::new();
    for path in found
        .iter()
        .filter_map(|entry| entry.archive_path.as_deref())
    {
        if holding.contains_key(path.as_path()) {
            continue;
        }
        let archive = read_archive(path, archives.get(path), cancel, index);
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        holding.insert(path, archive);
    }
    let entries = found
        .par_iter()
        .map_init(
            || {
                let cloud_status = crate::platform::platform().cloud_status_probe(root);
                (cloud_status, WalkAttributes::default())
            },
            |(cloud_status, attributes), entry| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                if let Some(archive) = &entry.archive_path {
                    return match &holding[archive.as_path()] {
                        Archive::AsFound => Some(entry.clone()),
                        Archive::Gone => None,
                        Archive::Changed(members) => members.get(&entry.path).cloned(),
                    };
                }
                let path = path_text::decode(&entry.path);
                let metadata = match std::fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) if is_gone(&error) => return None,
                    // Not answering, or refused for now, is not gone.
                    Err(_) => return Some(entry.clone()),
                };
                let name = path.file_name()?.to_string_lossy().into_owned();
                let flags = attributes.of(&path, &metadata, &name);
                let cloud_status = cloud_status.as_ref();
                Some(found_entry(&path, name, &metadata, flags, cloud_status))
            },
        )
        .collect::<Vec<_>>();
    (!cancel.load(Ordering::Relaxed)).then(|| entries.into_iter().flatten().collect())
}

fn is_gone(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// What became of the archive at `path`, which the search read as `known`.
fn read_archive(
    path: &Path,
    known: Option<&FileStamp>,
    cancel: &AtomicBool,
    index: &Indexer<'_>,
) -> Archive {
    let stamp = match std::fs::metadata(path) {
        Ok(metadata) => FileStamp::from_metadata(&metadata),
        Err(error) if is_gone(&error) => return Archive::Gone,
        Err(_) => return Archive::AsFound,
    };
    if stamp.is_some() && stamp.as_ref() == known {
        return Archive::AsFound;
    }
    let checkpoint = || {
        if cancel.load(Ordering::Relaxed) {
            Err(std::io::Error::new(ErrorKind::Interrupted, "cancelled"))
        } else {
            Ok(())
        }
    };
    match index(path, &checkpoint) {
        Ok(members) => Archive::Changed(
            members
                .into_iter()
                .map(|entry| (entry.path.clone(), entry))
                .collect(),
        ),
        Err(error) => {
            if !cancel.load(Ordering::Relaxed) {
                log::warn!("Could not list {} again: {error}", path.display());
            }
            Archive::AsFound
        }
    }
}

#[cfg(test)]
#[path = "tests/found.rs"]
mod tests;
