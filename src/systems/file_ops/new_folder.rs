//! A folder created inside an archive. The whole archive is extracted and rebuilt, which
//! takes as long as a copy for a big one: the creation runs as an operation, with its
//! progress and Cancel, and leaves the original archive untouched until the rebuild is
//! published.
use super::{FileOpType, FileOperation, FileOperationManager};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The names a new folder tries: the plain one for 0, numbered ones after.
#[derive(Clone)]
pub(super) struct FolderNames(Arc<dyn Fn(usize) -> String + Send + Sync>);

impl std::fmt::Debug for FolderNames {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FolderNames")
    }
}

impl FileOperation {
    /// Creates in `parent`, a folder of an archive, the first free name among
    /// `names(0)`, `names(1)`… The operation's destination becomes the folder created.
    pub fn new_archive_folder(
        parent: PathBuf,
        names: impl Fn(usize) -> String + Send + Sync + 'static,
    ) -> Self {
        let mut operation = Self::new(FileOpType::NewFolder, Vec::new(), Some(parent), None);
        operation.folder_names = Some(FolderNames(Arc::new(names)));
        operation
    }
}

impl FileOperationManager {
    pub(super) fn perform_new_folder(
        op: &Arc<Mutex<FileOperation>>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        let parent = destination.ok_or("Missing destination")?;
        let names = op
            .lock()
            .unwrap()
            .folder_names
            .clone()
            .ok_or("Missing folder names")?;
        let created = crate::systems::archive_recovery::scope(|| {
            Self::create_archive_folder(op, &parent, &mut (0..).map(|index| (names.0)(index)))
        })?;
        op.lock().unwrap().destination = Some(created);
        Ok(())
    }

    /// Creates the first free name among `names` in `parent`, a folder of an archive,
    /// with one extraction and one rebuild however many names are taken.
    fn create_archive_folder(
        op: &Arc<Mutex<FileOperation>>,
        parent: &Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> Result<PathBuf, String> {
        use crate::systems::archive_workspace::{
            lock_for_operation, mutation_locks, virtual_destination, writable, ArchiveWorkspace,
        };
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
                locked.status = super::OpStatus::Running;
            }
        }
        let workspace = ArchiveWorkspace::open_for_operation(archive, op)?;
        op.lock().unwrap().archive_path_mappings =
            vec![(workspace.root().to_path_buf(), workspace.archive.clone())];
        for name in names {
            Self::archive_checkpoint(op)?;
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
}

#[cfg(test)]
#[path = "tests/new_folder.rs"]
mod tests;
