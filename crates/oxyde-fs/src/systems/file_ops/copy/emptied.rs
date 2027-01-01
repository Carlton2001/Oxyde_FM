//! What a cancelled transfer leaves of the folders it created for content that never came.
use super::super::{FileOpType, FileOperation, FileOperationManager, FILE_OPS_LOG_TARGET};
use crate::models::transaction::HistoryFileIdentity;
use crate::platform::platform;
use crate::systems::path_parents::HeldParents;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest time a cancelled transfer spends on it: a slow share keeps the rest, which Undo
/// removes.
const PATIENCE: Duration = Duration::from_secs(10);

impl FileOperationManager {
    /// Removes the folders a cancelled transfer created and left empty, each proved by its
    /// identity. Stay: what another program put there, the folders of a selected item already
    /// transferred whole, and those whose source a move removed.
    pub(super) fn remove_emptied_directories(op: &Arc<Mutex<FileOperation>>) {
        let candidates = {
            let operation = op.lock().unwrap();
            if !operation.cancel_flag.load(Ordering::Relaxed) {
                return;
            }
            operation.emptied_directories()
        };
        let end = Instant::now() + PATIENCE;
        let mut removed = HashSet::new();
        for Emptied {
            path,
            identity,
            moved_from,
        } in candidates
        {
            if Instant::now() > end {
                break;
            }
            // Gone without the move knowing: this folder is all that is left of it.
            if moved_from.is_some_and(|source| {
                !source.is_some_and(|source| {
                    std::fs::symlink_metadata(source).is_ok_and(|found| found.is_dir())
                })
            }) {
                continue;
            }
            match remove_empty(&path, identity) {
                Ok(()) => {
                    removed.insert(path);
                }
                Err(error) => match error.kind() {
                    io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound => {}
                    _ => log::info!(
                        target: FILE_OPS_LOG_TARGET,
                        "Empty folder of a cancelled transfer left at {}: {error}",
                        path.display()
                    ),
                },
            }
        }
        if removed.is_empty() {
            return;
        }
        let mut operation = op.lock().unwrap();
        operation.forget_directories(&removed);
        let left = operation.journaled_places();
        if left.is_empty() {
            crate::systems::archive_recovery::withdrawn(|place| {
                removed.iter().any(|folder| folder.starts_with(place))
            });
        }
        let emptied: HashSet<&Path> = removed.iter().flat_map(|path| path.ancestors()).collect();
        let withdrawn: Vec<PathBuf> = operation
            .item_destinations
            .iter()
            .filter(|(place, _)| emptied.contains(place.as_path()) && !left.contains(*place))
            .map(|(_, source)| source.clone())
            .collect();
        for source in withdrawn {
            operation.item_withdrawn(&source);
        }
    }
}

/// A folder the operation created, and left empty as far as it knows.
struct Emptied {
    path: PathBuf,
    identity: HistoryFileIdentity,
    /// For a move, where it came from: None when that is not known.
    moved_from: Option<Option<PathBuf>>,
}

impl FileOperation {
    /// The places the journal knows something at besides the folders created, and the folders
    /// above them.
    fn filled_places(&self) -> HashSet<PathBuf> {
        let files = self.created_files.iter().chain(&self.overwritten_files);
        let moved = self.moved_files.iter().map(|(_, place)| place);
        // Their sources are gone: an empty folder may be all that is left of one.
        let folders = self.moved_dirs.iter().map(|(_, place)| place);
        let renamed = self.renamed_dirs.iter().map(|folder| &folder.path);
        let links = self.created_links.iter().chain(&self.moved_links);
        let links = links.map(|link| &link.path);
        let places = files.chain(moved).chain(folders).chain(renamed);
        with_folders(places.chain(links))
    }

    /// The same with the folders created.
    fn journaled_places(&self) -> HashSet<PathBuf> {
        let mut places = self.filled_places();
        places.extend(with_folders(self.created_dirs.iter()));
        places
    }

    /// For a move, where the folder it created at `place` came from.
    fn moved_from(&self, place: &Path) -> Option<PathBuf> {
        place.ancestors().find_map(|folder| {
            let source = self.item_destinations.get(folder)?;
            let below = place.strip_prefix(folder).ok()?;
            Some(source.iter().chain(below).collect())
        })
    }

    /// The folders created in which the journal knows nothing, the deepest first.
    fn emptied_directories(&self) -> Vec<Emptied> {
        let kept = self.filled_places();
        let whole = self.whole_places();
        let is_move = self.op_type == FileOpType::Move;
        let identities: HashMap<&Path, HistoryFileIdentity> = self
            .copied_directory_identities
            .iter()
            .filter_map(|(path, identity)| Some((path.as_path(), identity.snapshot()?)))
            .collect();
        let mut emptied: Vec<_> = self
            .created_dirs
            .iter()
            .filter(|path| !kept.contains(*path))
            .filter(|path| !path.ancestors().any(|folder| whole.contains(folder)))
            .filter_map(|path| {
                Some(Emptied {
                    path: path.clone(),
                    identity: *identities.get(path.as_path())?,
                    moved_from: is_move.then(|| self.moved_from(path)),
                })
            })
            .collect();
        emptied.sort_by_key(|folder| std::cmp::Reverse(folder.path.components().count()));
        emptied
    }

    fn forget_directories(&mut self, removed: &HashSet<PathBuf>) {
        self.created_dirs.retain(|path| !removed.contains(path));
        self.copied_directory_identities
            .retain(|(path, _)| !removed.contains(path));
        self.directory_attributes
            .retain(|(path, _)| !removed.contains(path));
    }
}

/// `places` and the folders above them.
fn with_folders<'a>(places: impl Iterator<Item = &'a PathBuf>) -> HashSet<PathBuf> {
    let mut all: HashSet<&Path> = HashSet::new();
    for place in places {
        for folder in place.ancestors() {
            // Those above are then known too.
            if !all.insert(folder) {
                break;
            }
        }
    }
    all.into_iter().map(Path::to_path_buf).collect()
}

fn remove_empty(path: &Path, expected: HistoryFileIdentity) -> io::Result<()> {
    let parents = HeldParents::new(path)?;
    let folder = platform().track_operation_directory(parents.directory(), path)?;
    if !expected.matches(&folder)? {
        return Err(io::Error::other("another folder has its name"));
    }
    let identity = platform().file_identity(&folder)?;
    drop(folder);
    platform().remove_empty_operation_directory(parents.directory(), path, identity)?;
    platform().confirm_removal(parents.directory(), path, identity)
}

#[cfg(test)]
#[path = "tests/emptied.rs"]
mod tests;
