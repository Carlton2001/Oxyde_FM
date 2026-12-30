//! Move files by renaming them, one by one, where their volume allows it.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager};
use super::out_of_trash::OutOfTrash;
use crate::platform::ProtectedChange;
use crate::systems::copy_stages::CopyStages;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::given_names::GivenNames;
use crate::systems::source_selection::SelectedFile;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A file, its destination, and whether it replaces one.
type PlannedFile = (SelectedFile, PathBuf, bool);

fn closed(error: &io::Error, source: &Path, destination: &Path, failures: &Failures) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
        && (destination
            .parent()
            .is_some_and(|folder| failures.closed(ProtectedChange::AddFile { folder }))
            || failures.closed(ProtectedChange::Remove { item: source }))
}

impl FileOperationManager {
    /// The files that go to another volume, or that only an administrator may put there or
    /// take away, which are copied instead.
    ///
    /// A rename preserves the file itself and does not read its contents. The file system
    /// determines volume boundaries (including mount points), rather than the UI's disk
    /// estimate.
    pub(super) fn rename_files(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        files: Vec<PlannedFile>,
        names: &GivenNames,
        failures: &Failures,
        (processed_bytes, processed_files): (&AtomicU64, &AtomicUsize),
        (stages, bin): (&CopyStages, &OutOfTrash),
    ) -> Result<Vec<PlannedFile>, String> {
        let mut remaining = Vec::new();
        for (mut source, mut destination, replace) in files {
            Self::archive_checkpoint(op)?;
            op.lock().unwrap().item_started(source.path());
            loop {
                let parents = tree
                    .file_parents(
                        &destination,
                        &mut || Self::archive_checkpoint(op).map_err(std::io::Error::other),
                        &mut |created| Self::record_created_copy_directory(op, tree, created, true),
                    )
                    .map_err(|e| format!("Cannot hold destination {:?}: {e}", destination))?;
                match crate::systems::path_parents::move_selected_file_with_parents(
                    &source,
                    &destination,
                    replace,
                    parents,
                    &mut || Self::archive_checkpoint(op).map_err(std::io::Error::other),
                ) {
                    Ok((size, identity)) => {
                        let moved = identity.as_ref().and_then(|identity| identity.snapshot());
                        bin.take_rights(source.path(), &destination, tree, |item| {
                            moved.map_or(Ok(false), |moved| moved.matches(item))
                        });
                        let mut locked = op.lock().unwrap();
                        locked.item_done(source.path());
                        locked.current_file = Some(source.path().to_string_lossy().into_owned());
                        if replace {
                            locked.overwritten_files.push(destination.clone());
                        }
                        if let Some(identity) = identity {
                            locked
                                .moved_file_identities
                                .push((destination.clone(), identity));
                        }
                        locked
                            .moved_files
                            .push((source.path().to_path_buf(), destination));
                        processed_bytes.fetch_add(size, Ordering::Relaxed);
                        processed_files.fetch_add(1, Ordering::Relaxed);
                        // Renamed, its data never left the device: nothing to read back.
                        stages.add_verified(size * 2);
                        locked.processed_bytes = processed_bytes.load(Ordering::Relaxed);
                        locked.processed_files = processed_files.load(Ordering::Relaxed);
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::CrossesDevices
                            || closed(&error, source.path(), &destination, failures) =>
                    {
                        remaining.push((source, destination, replace));
                    }
                    Err(error) => {
                        let place = (source.path(), destination.as_path());
                        if let Some(next) = Self::another_name(op, names, place, &error) {
                            destination = next;
                            continue;
                        }
                        let message = format!(
                            "Cannot move {:?} to {:?}: {error}",
                            source.path(),
                            destination
                        );
                        let failure = Failure {
                            step: FailedStep::Move,
                            source: source.path(),
                            destination: &destination,
                            reading: false,
                            size: source.size,
                            others: failures.several(),
                            refusal: Refusal::new(error, message),
                            change: None,
                        };
                        if failures.decide(failure, &|| false)? == Next::Again {
                            let planned = source.size;
                            source = source.again();
                            op.lock().unwrap().resized(planned, source.size);
                            continue;
                        }
                    }
                }
                break;
            }
        }
        Ok(remaining)
    }
}
