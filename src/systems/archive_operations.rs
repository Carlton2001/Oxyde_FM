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
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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
        FileOperationManager::perform_archive_transfer(
            op,
            sources,
            destination,
            is_move,
            resolutions,
        )
    }

    fn remove_entries(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: &[PathBuf],
    ) -> Result<Option<Vec<PathBuf>>, String> {
        FileOperationManager::remove_virtual_sources(op, sources)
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
        FileOperationManager::perform_compress(op, sources, destination)
    }

    fn extract(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        FileOperationManager::perform_extract(op, sources, destination)
    }

    fn check_conflicts(
        &self,
        sources: Vec<String>,
        target: String,
        check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
    ) -> Result<Vec<ConflictEntry>, CommandError> {
        let mut workspaces = ArchiveWorkspaces::default();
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
    let workspace = ArchiveWorkspace::open_for_operation(archive, op)?;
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
