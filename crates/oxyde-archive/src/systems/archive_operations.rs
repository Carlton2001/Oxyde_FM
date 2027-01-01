//! The archive side of the engine's contract ([`crate::systems::file_ops::archives`]):
//! temporary views, mutation locks, rebuilds and their limits. The application installs it
//! before any operation.
use crate::models::error::MemberNameFailure;
use crate::models::{CommandError, ConflictAction, ConflictEntry};
use crate::systems::archive_workspace::{
    check_writable, lock_for_operation, mutation_locks, virtual_destination, virtual_source,
    ArchiveWorkspace,
};
use crate::systems::file_ops::archives::{ArchiveOperations, ArchiveViewBudget};
use crate::systems::file_ops::{FileOperation, FileOperationManager, OpStatus};
use crate::systems::output_durability::Durability;
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[cfg(not(test))]
mod aside;
pub(in crate::systems) mod compress;
mod conflicts;
pub(in crate::systems) mod extract;
pub(in crate::systems) mod transfer;

#[doc(hidden)]
pub use compress::compress_with_limits_for_tests;
#[doc(hidden)]
pub use conflicts::{from_indexes as conflicts_from_indexes, from_views as conflicts_from_views};
#[doc(hidden)]
pub use extract::extract_within;

#[cfg(test)]
#[path = "archive_operations/tests/mod.rs"]
mod tests;

struct Archives;

static ARCHIVES: Archives = Archives;

/// Installs the archive operations of the engine, once per process.
pub fn install() {
    crate::systems::file_ops::archives::install(&ARCHIVES);
}

impl ArchiveOperations for Archives {
    fn virtual_source(&self, path: &Path) -> bool {
        virtual_source(path).is_some()
    }

    fn virtual_destination(&self, path: &Path) -> bool {
        virtual_destination(path).is_some()
    }

    fn transfer(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String> {
        transfer::transfer(op, sources, destination, is_move, resolutions)
    }

    fn remove_entries(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: &[PathBuf],
    ) -> Result<Option<Vec<PathBuf>>, String> {
        transfer::remove_entries(op, sources)
    }

    fn create_folder(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        parent: &Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> Result<PathBuf, String> {
        create_folder(op, parent, names)
    }

    fn compress(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        compress::compress(op, sources, destination)
    }

    fn extract(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        extract::extract(op, sources, destination)
    }

    fn check_conflicts(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError> {
        match conflicts::from_indexes(op, &sources, &target) {
            Some(conflicts) => Ok(conflicts),
            None => conflicts::from_views(op, sources, target, check),
        }
    }

    fn refused_name(&self, path: &Path) -> Option<MemberNameFailure> {
        crate::utils::archive_security::refused_name(path)
    }

    fn view_budget(&self) -> Box<dyn ArchiveViewBudget> {
        Box::new(ViewBudget {
            budget: ArchiveBudget::new(ArchiveLimits::WORKSPACE),
            entries: Cell::new(0),
            name_bytes: Cell::new(0),
        })
    }
}

/// A workspace's limits, and the names a copy into it gave its entries.
struct ViewBudget {
    budget: ArchiveBudget,
    entries: Cell<usize>,
    name_bytes: Cell<usize>,
}

impl ArchiveViewBudget for ViewBudget {
    fn check_entry_count(&self, count: usize) -> std::io::Result<()> {
        self.budget.check_entry_count(count)
    }

    fn remaining_entries(&self) -> (usize, usize) {
        let limit = self.budget.limits().max_entries;
        (limit.saturating_sub(self.entries.get()), limit)
    }

    fn checkpoint(
        &self,
        checkpoint: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.budget.checkpoint_mut(checkpoint)
    }

    fn exclude_wait(&self, wait: std::time::Duration) {
        self.budget.exclude_wait(wait);
    }

    fn entry(&self, name: &str, size: u64) -> Result<(), String> {
        self.budget.entry(name, size).map_err(|e| e.to_string())?;
        let name_bytes = self.name_bytes.get().checked_add(name.len());
        self.name_bytes
            .set(name_bytes.ok_or("Archive transfer names exceeded")?);
        if name.len() > crate::utils::archive_io_protocol::MAX_NAME
            || self.name_bytes.get() > 64 * 1024 * 1024
        {
            return Err("Archive transfer names exceeded".into());
        }
        self.entries.set(self.entries.get() + 1);
        Ok(())
    }
}

/// Creates the first free name among `names` in `parent`, a folder of an archive,
/// with one extraction and one rebuild however many names are taken.
fn create_folder(
    op: &Arc<Mutex<FileOperation>>,
    parent: &Path,
    names: &mut dyn Iterator<Item = String>,
) -> Result<PathBuf, String> {
    let (archive, internal) =
        virtual_destination(parent).ok_or("The folder is not inside an archive")?;
    check_writable(&archive)?;
    let locks = mutation_locks([archive.clone()])?;
    // Waiting for another edit of the same archive can be cancelled too.
    let _lock = lock_for_operation(&locks[0], op)?;
    {
        // The extraction already reports its bytes: it is not a calculation.
        let mut locked = op.lock().unwrap();
        if !locked.pause_flag.load(std::sync::atomic::Ordering::Relaxed) {
            locked.status = OpStatus::Running;
        }
    }
    let workspace = ArchiveWorkspace::open_for_operation(archive, op, Durability::View)?;
    op.lock().unwrap().set_archive_path_mappings(vec![(
        workspace.root().to_path_buf(),
        workspace.archive.clone(),
    )]);
    for name in names {
        FileOperationManager::archive_checkpoint(op)?;
        let child = if internal.is_empty() {
            name.clone()
        } else {
            format!("{internal}/{name}")
        };
        match workspace.create_directory(&child) {
            Ok(()) => {
                workspace.commit(op)?;
                return Ok(parent.join(name));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("Every folder name is taken".into())
}

/// The first name from `from` on that no entry occupies, and its index: 0 is `path`
/// itself, then « name (1).ext »… A broken link or an unreadable entry occupies its
/// name, so a publication refused there moves on instead of retrying it forever.
pub(in crate::systems) fn free_archive_path(path: &Path, from: usize) -> (PathBuf, usize) {
    let occupied = |candidate: &Path| !matches!(std::fs::symlink_metadata(candidate), Err(error) if error.kind() == std::io::ErrorKind::NotFound);
    (from..)
        .map(|index| (archive_candidate(path, index), index))
        .find(|(candidate, _)| !occupied(candidate))
        .expect("an unbounded range always yields a free name")
}

/// `path` for index 0, « name (index).ext » after, compound TAR suffixes kept whole.
fn archive_candidate(path: &Path, index: usize) -> PathBuf {
    if index == 0 {
        return path.to_path_buf();
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let compound = crate::utils::archive::split_compound_tar_suffix(&file_name);
    let (stem, extension) = if let Some((name, suffix)) = compound {
        (name.to_string(), Some(suffix.to_string()))
    } else {
        (
            stem.into_owned(),
            path.extension().map(|s| s.to_string_lossy().into_owned()),
        )
    };
    parent.join(match &extension {
        Some(ext) => format!("{stem} ({index}).{ext}"),
        None => format!("{stem} ({index})"),
    })
}
