//! The archive side of the engine's contract ([`crate::systems::file_ops::archives`]):
//! temporary views, mutation locks, rebuilds and their limits. The application installs it
//! before any operation.
use crate::models::{CommandError, ConflictAction, ConflictEntry};
use crate::systems::archive_workspace::{
    lock_for_operation, mutation_locks, virtual_destination, virtual_source, writable,
    ArchiveWorkspace, ArchiveWorkspaces,
};
use crate::systems::file_ops::archives::{ArchiveOperations, ArchiveViewBudget};
use crate::systems::file_ops::{FileOperation, FileOperationManager, OpStatus};
use crate::systems::output_durability::Durability;
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(in crate::systems) mod compress;
pub(in crate::systems) mod extract;
pub(in crate::systems) mod transfer;

#[doc(hidden)]
pub use compress::compress_with_limits_for_tests;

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
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError> {
        let mut workspaces = ArchiveWorkspaces::new(Durability::Metadata);
        let target = workspaces
            .resolve(Path::new(&target), true)
            .map_err(CommandError::ArchiveError)?;
        let sources = sources
            .iter()
            .map(|p| {
                workspaces
                    .resolve(Path::new(p), false)
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(CommandError::ArchiveError)?;
        let mut response = check(sources, target.to_string_lossy().into_owned())?;
        for conflict in &mut response {
            conflict.source.path = workspaces
                .display(Path::new(&conflict.source.path))
                .to_string_lossy()
                .into_owned();
            conflict.target.path = workspaces
                .display(Path::new(&conflict.target.path))
                .to_string_lossy()
                .into_owned();
        }
        Ok(response)
    }

    fn view_budget(&self) -> Box<dyn ArchiveViewBudget> {
        Box::new(ViewBudget {
            budget: ArchiveBudget::new(ArchiveLimits::WORKSPACE),
            entries: 0,
            name_bytes: 0,
        })
    }
}

/// A workspace's limits, and the names a copy into it gave its entries.
struct ViewBudget {
    budget: ArchiveBudget,
    entries: usize,
    name_bytes: usize,
}

impl ArchiveViewBudget for ViewBudget {
    fn check_entry_count(&self, count: usize) -> std::io::Result<()> {
        self.budget.check_entry_count(count)
    }

    fn remaining_entries(&self) -> (usize, usize) {
        let limit = self.budget.limits().max_entries;
        (limit.saturating_sub(self.entries), limit)
    }

    fn checkpoint(
        &self,
        checkpoint: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.budget.checkpoint_mut(checkpoint)
    }

    fn entry(&mut self, name: &str, size: u64) -> Result<(), String> {
        self.budget.entry(name, size).map_err(|e| e.to_string())?;
        self.name_bytes = self
            .name_bytes
            .checked_add(name.len())
            .ok_or("Archive transfer names exceeded")?;
        if name.len() > crate::utils::archive_io_protocol::MAX_NAME
            || self.name_bytes > 64 * 1024 * 1024
        {
            return Err("Archive transfer names exceeded".into());
        }
        self.entries += 1;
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
    if !writable(&archive) {
        return Err("This archive format is read-only".into());
    }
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
