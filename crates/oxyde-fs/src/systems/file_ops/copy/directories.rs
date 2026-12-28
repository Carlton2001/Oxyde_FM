//! The directories of a transfer: created before their content, given the attributes of their
//! sources once it is in place, their sources removed after a move.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager, FILE_OPS_LOG_TARGET};
use super::planned::Planned;
use crate::platform::DirectoryAttributes;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::given_names::{follow, GivenNames};
use crate::systems::source_directories::SourceDirectories;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
};

impl FileOperationManager {
    /// Those of `names` are to be new: any other merges into the one that has its name.
    /// `attributes` holds what each takes from its source.
    pub(super) fn create_directories(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        planned: &mut Planned,
        names: &GivenNames,
        (source_directories, attributes): (
            &mut SourceDirectories,
            &mut HashMap<PathBuf, DirectoryAttributes>,
        ),
        failures: &Failures,
        is_move: bool,
    ) -> Result<(), String> {
        let cancel = op.lock().unwrap().cancel_flag.clone();
        let mut left: Vec<PathBuf> = Vec::new();
        for index in 0..planned.directories.len() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let (source, mut directory) = planned.directories[index].clone();
            let source = source.as_path();
            if left.iter().any(|folder| source.starts_with(folder)) {
                continue;
            }
            op.lock().unwrap().item_directory(source, false);
            loop {
                let record = &mut |created: &Path| {
                    Self::record_created_copy_directory(op, tree, created, is_move)
                };
                let checkpoint = &mut || Self::archive_checkpoint(op).map_err(io::Error::other);
                let refused = if names.gave(&directory) {
                    let reserved = tree.reserve_copy_directory(&directory, checkpoint, record);
                    reserved.map_err(|error| (error, "Cannot create new copy directory"))
                } else {
                    let ensured = tree.ensure_directory(&directory, checkpoint, record);
                    ensured
                        .map(|_| ())
                        .map_err(|error| (error, "Cannot create directory"))
                };
                let Err((error, failed)) = refused else {
                    op.lock().unwrap().item_directory(source, true);
                    break;
                };
                if let Some(next) = Self::another_name(op, names, (source, &directory), &error) {
                    planned.renamed(&directory, &next);
                    let below = |place: &Path| place.strip_prefix(tree.path()).map(PathBuf::from);
                    if let (Ok(from), Ok(to)) = (below(&directory), below(&next)) {
                        let mut operation = op.lock().unwrap();
                        operation.left_out_follows(source, &from, &to);
                    }
                    source_directories.renamed(&directory, &next);
                    let moved = std::mem::take(attributes).into_iter();
                    let moved = moved.map(|(mut place, kept)| {
                        follow(&mut place, &directory, &next);
                        (place, kept)
                    });
                    *attributes = moved.collect();
                    directory = next;
                    continue;
                }
                let message = format!("{failed} {directory:?}: {error}");
                let next = planned.directory_refused(
                    op,
                    failures,
                    (source, &directory),
                    Refusal::new(error, message),
                    source_directories,
                )?;
                if next == Next::LeftOut {
                    left.push(source.to_path_buf());
                    break;
                }
            }
        }
        Ok(())
    }

    /// Removes the source folders a move emptied. Those that hold an item left out stay.
    pub(super) fn remove_source_directories(
        op: &Arc<Mutex<FileOperation>>,
        mut source_directories: SourceDirectories,
        failures: &Failures,
    ) -> Result<(), String> {
        let (cancel, kept) = {
            let operation = op.lock().unwrap();
            let left = operation.left_out.files.iter();
            let kept: HashSet<PathBuf> = left
                .flat_map(|(source, _)| source.ancestors())
                .map(Path::to_path_buf)
                .collect();
            source_directories.leave_with(operation.left_out.links.clone());
            (operation.cancel_flag.clone(), kept)
        };
        source_directories
            .remove_empty_but(
                &kept,
                &mut || {
                    if cancel.load(Ordering::Relaxed) {
                        Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Operation cancelled",
                        ))
                    } else {
                        Ok(())
                    }
                },
                &mut |directory, destination, error| {
                    let message = error.to_string();
                    let failure = Failure {
                        step: FailedStep::Removal,
                        source: directory,
                        destination,
                        reading: true,
                        size: 0,
                        others: true,
                        refusal: Refusal::new(error, message),
                    };
                    let next = failures.decide(failure, &|| false);
                    if next == Ok(Next::LeftOut) {
                        // Counted from now on: its content went without it.
                        op.lock().unwrap().total_files += 1;
                    }
                    next.map(|next| next == Next::Again)
                        .map_err(io::Error::other)
                },
                &mut |directory, destination| {
                    let mut journal = op.lock().unwrap();
                    journal.item_directory_removed(directory);
                    journal
                        .moved_dirs
                        .push((directory.to_path_buf(), destination.to_path_buf()));
                    journal.moved_directory_identities.push((
                        directory.to_path_buf(),
                        crate::models::transaction::HistoryDirectoryIdentity::vacant(),
                    ));
                },
            )
            .map_err(|error| error.to_string())
    }

    /// Runs once every child is in place: a later creation would change the dates
    /// again. Existing directories merged into are never touched. A destination
    /// that cannot keep an attribute does not fail the copy.
    pub(super) fn restore_created_directories(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        sources: &HashMap<PathBuf, DirectoryAttributes>,
    ) {
        let created = op.lock().unwrap().created_dirs.clone();
        let mut created: Vec<_> = created
            .into_iter()
            .filter_map(|path| sources.get(&path).map(|source| (path, source)))
            .collect();
        created.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
        // Undo and Redo give them again to the folders they recreate.
        op.lock().unwrap().directory_attributes.extend(
            created
                .iter()
                .map(|(path, source)| (path.clone(), (*source).clone())),
        );
        for (path, source) in created {
            if let Err(error) = tree.restore_directory(&path, source) {
                log::warn!(
                    target: FILE_OPS_LOG_TARGET,
                    "Directory attributes not kept for {}: {error}",
                    path.display()
                );
            }
        }
    }
}
