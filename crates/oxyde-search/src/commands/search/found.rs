//! What a finished search found, read again without searching: any file operation asks its
//! list anew, and walking a whole drive for each would never end.
use super::{found_entry, Indexer};
use crate::models::{FileEntry, FileStamp};
use crate::utils::{path_text, visibility::WalkAttributes};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::Metadata;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Entries found in one folder from which the folder is listed rather than each asked for:
/// Windows opens a file to answer, and lists hundreds of them in that time.
const LISTED_FROM: usize = 2;

/// Entries listed for each one found, at most.
const LISTED_PER_RESULT: usize = 32;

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
    let mut left: Vec<Option<FileEntry>> = Vec::new();
    left.resize_with(found.len(), || None);
    // The ranks in `found` of what each folder holds.
    let mut folders: HashMap<Option<&Path>, Vec<usize>> = HashMap::new();
    for (rank, entry) in found.iter().enumerate() {
        match &entry.archive_path {
            Some(archive) => {
                left[rank] = match &holding[archive.as_path()] {
                    Archive::AsFound => Some(entry.clone()),
                    Archive::Gone => None,
                    Archive::Changed(members) => members.get(&entry.path).cloned(),
                }
            }
            None => folders
                .entry(Path::new(&entry.path).parent())
                .or_default()
                .push(rank),
        }
    }
    let read: Vec<Vec<(usize, FileEntry)>> = folders
        .into_par_iter()
        .map_init(
            || {
                let cloud_status = crate::platform::platform().cloud_status_probe(root);
                (cloud_status, WalkAttributes::default())
            },
            |(cloud_status, attributes), (_, ranks)| {
                let cloud_status = cloud_status.as_ref();
                read_folder(found, &ranks, cloud_status, attributes, cancel)
            },
        )
        .collect();
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    for (rank, entry) in read.into_iter().flatten() {
        left[rank] = Some(entry);
    }
    Some(left.into_iter().flatten().collect())
}

/// The entries of `found` at `ranks`, all of one folder, as they are now, without what is gone.
fn read_folder(
    found: &[FileEntry],
    ranks: &[usize],
    cloud_status: Option<&crate::platform::CloudStatusProbe>,
    attributes: &mut WalkAttributes,
    cancel: &AtomicBool,
) -> Vec<(usize, FileEntry)> {
    let paths: Vec<PathBuf> = ranks
        .iter()
        .map(|&rank| path_text::decode(&found[rank].path))
        .collect();
    let mut listed = if ranks.len() >= LISTED_FROM {
        list(&paths, cancel)
    } else {
        HashMap::new()
    };
    let entries = ranks.iter().zip(&paths).filter_map(|(&rank, path)| {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let name = path.file_name()?;
        let metadata = match listed.remove(name) {
            Some(metadata) => metadata,
            // Asked by itself, whatever the reason the list left it out.
            None => match std::fs::symlink_metadata(path) {
                Ok(metadata) => metadata,
                Err(error) if is_gone(&error) => return None,
                // Not answering, or refused for now, is not gone.
                Err(_) => return Some((rank, found[rank].clone())),
            },
        };
        let name = name.to_string_lossy().into_owned();
        let flags = attributes.of(path, &metadata, &name);
        let entry = found_entry(path, name, &metadata, flags, cloud_status);
        Some((rank, entry))
    });
    entries.collect()
}

/// What the folder holding `paths` tells of them, as the search read it. The list stops
/// when it turns out much longer than what is looked for in it.
fn list(paths: &[PathBuf], cancel: &AtomicBool) -> HashMap<OsString, Metadata> {
    let wanted: HashSet<&OsStr> = paths.iter().filter_map(|path| path.file_name()).collect();
    let folder = paths.first().and_then(|path| path.parent());
    let Some(entries) = folder.and_then(|folder| std::fs::read_dir(folder).ok()) else {
        return HashMap::new();
    };
    entries
        .map_while(Result::ok)
        .take(paths.len() * LISTED_PER_RESULT)
        .take_while(|_| !cancel.load(Ordering::Relaxed))
        .filter_map(|entry| {
            let name = entry.file_name();
            let metadata = wanted.contains(name.as_os_str()).then(|| entry.metadata());
            Some((name, metadata?.ok()?))
        })
        .collect()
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
