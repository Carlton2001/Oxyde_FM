//! Move files by renaming them, one by one, where their volume allows it.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager};
use super::out_of_trash::OutOfTrash;
use crate::platform::{platform, ProtectedChange};
use crate::systems::copy_stages::CopyStages;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::given_names::GivenNames;
use crate::systems::source_selection::SelectedFile;
use std::collections::HashSet;
use std::fs::File;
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

/// The volumes between which the system refused a rename: the other files of the same move that
/// go from one to the other are not tried. Nothing is concluded from one volume that refuses
/// within itself, as two mounts of it do: each file is tried there.
#[derive(Default)]
struct Boundaries {
    refused: HashSet<(u64, u64)>,
    /// The last destination folder, with its volume if known.
    last: Option<(PathBuf, Option<u64>)>,
}

impl Boundaries {
    /// The volume of the held `folder` that `destination` goes into.
    fn volume_of(&mut self, destination: &Path, folder: &File) -> Option<u64> {
        let parent = destination.parent()?;
        match &self.last {
            Some((known, volume)) if known == parent => *volume,
            _ => {
                let volume = platform().file_identity(folder).ok().map(|it| it.volume());
                self.last = Some((parent.to_path_buf(), volume));
                volume
            }
        }
    }

    fn refused(&mut self, from: u64, into: Option<u64>) {
        if let Some(into) = into.filter(|into| *into != from) {
            self.refused.insert((from, into));
        }
    }

    fn separate(&self, from: u64, into: Option<u64>) -> bool {
        into.is_some_and(|into| self.refused.contains(&(from, into)))
    }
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
        let mut boundaries = Boundaries::default();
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
                let into = boundaries.volume_of(&destination, parents.directory());
                if boundaries.separate(source.volume(), into) {
                    remaining.push((source, destination, replace));
                    break;
                }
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
                        if error.kind() == std::io::ErrorKind::CrossesDevices {
                            boundaries.refused(source.volume(), into);
                        }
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

#[cfg(test)]
#[path = "tests/boundaries.rs"]
mod tests;
