//! Move a selected folder by renaming it whole, as Explorer and Nautilus do, when its
//! name is free in the destination on the same volume.
use super::super::{FileOperation, FileOperationManager};
use crate::models::transaction::{
    HistoryDirectoryIdentity, HistoryFileIdentity, HistoryRenamedDirectory,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A folder the plan moves whole, proved by the identity its selection verified.
pub(super) struct WholeFolder {
    pub source: PathBuf,
    pub identity: HistoryFileIdentity,
    pub destination: PathBuf,
}

/// Windows renames no folder while a program holds one of the items below it, nor one
/// the user may not delete, and a sync client may refuse to let one leave its folder.
/// Nothing moved: its items may still go one by one, as far as they allow. Not when the
/// folder is gone or its name taken meanwhile, which the user must know.
fn moves_by_items(error: &std::io::Error) -> bool {
    cfg!(target_os = "windows")
        && error.raw_os_error().is_some()
        && !matches!(
            error.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::AlreadyExists
        )
}

impl FileOperationManager {
    /// The plan checked that one rename can reach the destination, on its mount. False
    /// when the folder, left in place, has to move item by item.
    pub(super) fn move_whole_directory(
        op: &Arc<Mutex<FileOperation>>,
        folder: &WholeFolder,
    ) -> Result<bool, String> {
        let WholeFolder {
            source,
            identity,
            destination,
        } = folder;
        op.lock().unwrap().item_started(source);
        let renamed = crate::systems::item_rename::rename_captured_with_checkpoint(
            source,
            destination,
            Some(*identity),
            &mut || Self::archive_checkpoint(op).map_err(std::io::Error::other),
        );
        let identity = match renamed {
            Ok(identity) => identity,
            // The name now holds another folder than the one selected.
            Err(error)
                if error.get_ref().is_some_and(|inner| {
                    inner.is::<crate::models::error::HistoryRenameFailure>()
                }) =>
            {
                return Err(
                    crate::models::error::SourceSelectionFailure::changed(source).to_string(),
                );
            }
            Err(error) if moves_by_items(&error) => {
                log::info!("{} moves item by item: {error}", source.display());
                return Ok(false);
            }
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err("error_access_denied".to_string());
            }
            Err(error) => {
                return Err(format!(
                    "Cannot move {:?} to {:?}: {error}",
                    source, destination
                ))
            }
        };
        if identity.is_none() {
            log::warn!(
                "Moved folder identity unavailable for {}",
                destination.display()
            );
        }
        let proof = HistoryDirectoryIdentity::vacant();
        proof.refresh(identity);
        let mut journal = op.lock().unwrap();
        journal.renamed_dirs.push(HistoryRenamedDirectory {
            source: source.to_path_buf(),
            path: destination.to_path_buf(),
            identity: proof,
        });
        journal.item_complete(source);
        journal.current_file = Some(source.to_string_lossy().into_owned());
        Ok(true)
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "tests/whole_moves.rs"]
mod tests;
