//! Move a selected folder by renaming it whole, as Explorer and Nautilus do, when its
//! name is free in the destination on the same volume.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager};
use crate::models::transaction::{
    HistoryDirectoryIdentity, HistoryFileIdentity, HistoryRenamedDirectory,
};
use crate::platform::ProtectedChange;
use crate::systems::given_names::GivenNames;
use crate::systems::path_parents::SharedParents;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A folder the plan moves whole, proved by the identity its selection verified.
pub(super) struct WholeFolder {
    pub source: PathBuf,
    pub identity: HistoryFileIdentity,
    pub destination: PathBuf,
}

/// The guards of both parents, kept from one folder to the next.
#[derive(Default)]
struct Guards {
    source: SharedParents,
    destination: SharedParents,
}

/// Folders left in place, that have to move item by item, with their identity and where
/// each goes.
pub(super) type Opened = HashMap<PathBuf, (HistoryFileIdentity, PathBuf)>;

impl WholeFolder {
    /// The folder its name leads to now, for the user who tries again.
    fn select_again(&mut self) {
        use crate::systems::source_selection::{SelectedEntry, SelectionParents};
        let selected = SelectedEntry::select_in(&self.source, &mut SelectionParents::default());
        if let Ok(identity) = selected.and_then(|folder| folder.directory_identity()) {
            self.identity = identity;
        }
    }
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

/// Whether only an administrator could take the folder away or put it there: its items are
/// copied, and belong to whoever creates them.
fn closed(error: &std::io::Error, folder: &WholeFolder, failures: &Failures) -> bool {
    let added = folder.destination.parent();
    error.kind() == std::io::ErrorKind::PermissionDenied
        && (added.is_some_and(|folder| failures.closed(ProtectedChange::AddFolder { folder }))
            || failures.closed(ProtectedChange::Remove {
                item: &folder.source,
            }))
}

impl FileOperationManager {
    /// Renames the folders planned whole. Returns those left in place.
    pub(super) fn move_whole_directories(
        op: &Arc<Mutex<FileOperation>>,
        folders: &mut [WholeFolder],
        names: &GivenNames,
        failures: &Failures,
        processed_files: &AtomicUsize,
    ) -> Result<Opened, String> {
        let mut opened = Opened::default();
        let mut guards = Guards::default();
        for folder in folders {
            if Self::waited_checkpoint(op)? {
                guards = Guards::default();
            }
            loop {
                match Self::move_whole_directory(op, folder, &mut guards, failures) {
                    Ok(true) => {
                        processed_files.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(false) => {
                        let place = (folder.identity, folder.destination.clone());
                        opened.insert(folder.source.clone(), place);
                    }
                    Err(refusal) => {
                        // Nothing stays held while the user is asked.
                        guards = Guards::default();
                        let place = (folder.source.as_path(), folder.destination.as_path());
                        if let Some(next) = Self::another_name(op, names, place, &refusal.error) {
                            folder.destination = next;
                            continue;
                        }
                        let failure = Failure {
                            step: FailedStep::Move,
                            source: &folder.source,
                            destination: &folder.destination,
                            reading: false,
                            size: 0,
                            others: failures.several(),
                            refusal,
                            change: None,
                        };
                        if failures.decide(failure, &|| false)? == Next::Again {
                            folder.select_again();
                            continue;
                        }
                    }
                }
                break;
            }
        }
        Ok(opened)
    }

    /// The plan checked that one rename can reach the destination, on its mount. False
    /// when the folder, left in place, has to move item by item.
    fn move_whole_directory(
        op: &Arc<Mutex<FileOperation>>,
        folder: &WholeFolder,
        guards: &mut Guards,
        failures: &Failures,
    ) -> Result<bool, Refusal> {
        let WholeFolder {
            source,
            identity,
            destination,
        } = folder;
        op.lock().unwrap().item_started(source);
        let renamed = guards.source.of(source).and_then(|source_parents| {
            crate::systems::item_rename::rename_held_with_checkpoint(
                (source, source_parents),
                (destination, guards.destination.of(destination)?),
                Some(*identity),
                &mut || Self::archive_checkpoint(op).map_err(std::io::Error::other),
            )
        });
        let identity = match renamed {
            Ok(identity) => identity,
            // The name now holds another folder than the one selected.
            Err(error)
                if error.get_ref().is_some_and(|inner| {
                    inner.is::<crate::models::error::HistoryRenameFailure>()
                }) =>
            {
                let error = crate::models::error::SourceSelectionFailure::changed(source);
                let message = error.to_string();
                return Err(Refusal::new(error, message));
            }
            Err(error) if moves_by_items(&error) || closed(&error, folder, failures) => {
                log::info!("{} moves item by item: {error}", source.display());
                return Ok(false);
            }
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(Refusal::new(error, "error_access_denied".to_string()));
            }
            Err(error) => {
                let message = format!("Cannot move {source:?} to {destination:?}: {error}");
                return Err(Refusal::new(error, message));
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
