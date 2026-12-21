//! A folder created inside an archive. The whole archive is extracted and rebuilt, which
//! takes as long as a copy for a big one: the creation runs as an operation, with its
//! progress and Cancel, and leaves the original archive untouched until the rebuild is
//! published.
use super::archives::archive_operations;
use super::{FileOpType, FileOperation, FileOperationManager};
use std::path::PathBuf;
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
            archive_operations().create_folder(
                op,
                &parent,
                &mut (0..).map(|index| (names.0)(index)),
            )
        })?;
        op.lock().unwrap().destination = Some(created);
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/new_folder.rs"]
mod tests;
