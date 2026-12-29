use super::archives::archive_operations;
use super::{FileOpType, FileOperation, FileOperationManager, OpStatus, RestoreNormalPriority};
use crate::models::transaction::HistoryReach;
use crate::models::{HistoryManager, Transaction, TransactionDetails, TransactionType};
use crate::platform::{follow_turbo_priority, ThreadPriority};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

impl FileOperationManager {
    pub(super) async fn execute_operation(
        history_manager: Arc<HistoryManager>,
        op: Arc<Mutex<FileOperation>>,
    ) {
        let op_clone = op.clone();
        let started_at = std::time::Instant::now();
        {
            let operation = op.lock().unwrap();
            if matches!(operation.op_type, FileOpType::Copy | FileOpType::Move) {
                log::info!(target: "oxyde::copy_timing", "copy_operation_start op={} type={:?} turbo={}",
                    operation.id, operation.op_type, operation.turbo);
            } else if matches!(operation.op_type, FileOpType::Delete | FileOpType::Trash) {
                log::info!(target: "oxyde::delete_timing", "delete_operation_start op={} type={:?} selected={} turbo={}",
                    operation.id, operation.op_type, operation.sources.len(), operation.turbo);
            }
        }

        // Run blocking IO in a separate thread
        let result = tokio::task::spawn_blocking(move || {
            let _priority_guard = RestoreNormalPriority;
            let (op_type, sources, destination, initial_turbo, resolutions, redo_copy) = {
                let mut locked = op_clone.lock().unwrap();
                locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
                    OpStatus::Paused
                } else {
                    OpStatus::Calculating
                };
                locked.started_at = Some(started_at);
                let turbo = locked.turbo_flag.load(Ordering::Relaxed);
                (
                    locked.op_type.clone(),
                    locked.sources.clone(),
                    locked.destination.clone(),
                    turbo,
                    locked.resolutions.clone(),
                    locked.redo_copy.clone(),
                )
            };

            // Each operation then follows Turbo with its own priority.
            follow_turbo_priority(initial_turbo, ThreadPriority::Normal);
            if let Some(job) = redo_copy {
                return Self::perform_redo_copy(&op_clone, job);
            }

            let archives = archive_operations();
            op_clone.lock().unwrap().item_tracking_atomic =
                matches!(
                    op_type,
                    FileOpType::Compress | FileOpType::Extract | FileOpType::NewFolder
                ) || sources.iter().any(|path| archives.virtual_source(path))
                    || destination
                        .as_ref()
                        .is_some_and(|path| archives.virtual_destination(path));
            match op_type {
                FileOpType::Copy => {
                    Self::perform_copy(&op_clone, sources, destination, false, resolutions)
                }
                FileOpType::Move => {
                    Self::perform_copy(&op_clone, sources, destination, true, resolutions)
                }
                FileOpType::Delete => Self::perform_delete(&op_clone, sources),
                FileOpType::Trash => Self::perform_trash(&op_clone, sources),
                FileOpType::Compress => archives.compress(&op_clone, sources, destination),
                FileOpType::Extract => archives.extract(&op_clone, sources, destination),
                FileOpType::NewFolder => Self::perform_new_folder(&op_clone, destination),
                FileOpType::Format => Self::perform_format(&op_clone),
            }
        })
        .await;

        // Restore priority or cleanup if needed... (already done in thread pool worker thread)

        // Handle result of the blocking task
        let final_status = match result {
            Ok(Ok(_)) => OpStatus::Completed,
            Ok(Err(e)) => OpStatus::Error(e),
            Err(join_err) => OpStatus::Error(format!("Task execution failed: {}", join_err)),
        };

        // The agreement was for this operation alone.
        let agreement = op.lock().unwrap().agreement.clone();
        agreement.end();
        let closed = agreement.closed_to_user();

        let mut locked = op.lock().unwrap();
        locked.duration_ms = locked
            .active_duration()
            .map(|active| active.as_millis().min(u64::MAX as u128) as u64);
        Self::finish_status(&mut locked, final_status.clone());
        // Keep the bounded graph for final cards and persisted history.
        locked.bytes_per_second = 0;
        locked.speed_sample_at = None;
        locked.speed_sample_bytes = 0;

        // Record exact filesystem effects, including partial or cancelled work,
        // so Undo never guesses from the original top-level paths.
        let has_effects = !locked.deleted_items.is_empty()
            || !locked.created_files.is_empty()
            || !locked.created_dirs.is_empty()
            || !locked.overwritten_files.is_empty()
            || !locked.moved_files.is_empty()
            || !locked.moved_dirs.is_empty()
            || !locked.copied_files.is_empty()
            || !locked.created_links.is_empty()
            || !locked.moved_links.is_empty()
            || !locked.renamed_dirs.is_empty();
        if final_status == OpStatus::Completed || has_effects {
            let archives = archive_operations();
            let from_archive = locked.sources.iter().any(|p| archives.virtual_source(p));
            let into_archive = locked
                .destination
                .as_ref()
                .is_some_and(|p| archives.virtual_destination(p));
            // A copy out of an archive into a folder is undone like any copy, but its
            // sources were a temporary view of the archive. History reverses no other
            // transfer touching an archive: its entry only keeps Undo from going further.
            let reach = match (from_archive, into_archive, &locked.op_type) {
                (false, false, _) if closed => HistoryReach::ClosedBarrier,
                // Redo has no administrator to ask for.
                (false, false, _) if agreement.used() => HistoryReach::UndoOnly,
                (false, false, _) => portable_reach(&locked),
                (true, false, FileOpType::Copy) => HistoryReach::UndoOnly,
                _ => HistoryReach::Barrier,
            };
            // A Redo moves its own entry.
            let tx_type = if locked.redo_copy.is_some() || locked.unrecorded {
                None
            } else {
                match locked.op_type {
                    FileOpType::Copy => Some(TransactionType::Copy),
                    FileOpType::Move => Some(TransactionType::Move),
                    FileOpType::Trash => Some(TransactionType::Delete),
                    FileOpType::Delete => None,
                    // A folder created in an archive was never undone.
                    FileOpType::Compress | FileOpType::Extract | FileOpType::NewFolder => None,
                    // Nothing undoes a format.
                    FileOpType::Format => None,
                }
            };

            let barrier = matches!(
                reach,
                HistoryReach::Barrier | HistoryReach::PortableBarrier | HistoryReach::ClosedBarrier
            );
            let has_undoable_effects = barrier
                || match locked.op_type {
                    FileOpType::Copy => {
                        !locked.created_files.is_empty()
                        || !locked.created_dirs.is_empty()
                        || !locked.created_links.is_empty()
                        // Keep an overwrite-only copy as an undo-history
                        // barrier so Undo cannot accidentally target an older action.
                        || !locked.overwritten_files.is_empty()
                    }
                    FileOpType::Move => {
                        !locked.created_files.is_empty()
                            || !locked.created_dirs.is_empty()
                            || !locked.moved_files.is_empty()
                            || !locked.moved_dirs.is_empty()
                            || !locked.created_links.is_empty()
                            || !locked.moved_links.is_empty()
                            || !locked.renamed_dirs.is_empty()
                    }
                    // Only what reached the trash is journaled.
                    FileOpType::Trash => !locked.deleted_items.is_empty(),
                    _ => true,
                };
            if let Some(t_type) = tx_type.filter(|_| has_undoable_effects) {
                let sources_str: Vec<String> = locked
                    .sources
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                let sources_str = if matches!(locked.op_type, FileOpType::Trash) {
                    locked
                        .deleted_items
                        .iter()
                        .map(|entry| entry.path.clone())
                        .collect()
                } else {
                    sources_str
                };
                let target_str = locked
                    .destination
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string());

                let details = TransactionDetails {
                    deleted_items: Some(locked.deleted_items.clone()),
                    created_links: Some(locked.created_links.clone()),
                    moved_links: Some(locked.moved_links.clone()),
                    directory_attributes: Some(locked.directory_attributes.clone()),
                    renamed_dirs: Some(locked.renamed_dirs.clone()),
                    renamed_item_identity: None,
                    moved_directory_identities: Some(
                        locked
                            .moved_directory_identities
                            .iter()
                            .map(|(path, identity)| {
                                (path.to_string_lossy().into_owned(), identity.clone())
                            })
                            .collect(),
                    ),
                    new_folder_identity: None,
                    new_links: Vec::new(),
                    pasted_file: None,
                    undo_left: Vec::new(),
                    moved_file_identities: Some(
                        locked
                            .moved_file_identities
                            .iter()
                            .map(|(path, identity)| {
                                (path.to_string_lossy().into_owned(), identity.clone())
                            })
                            .collect(),
                    ),
                    copied_directory_identities: Some(
                        locked
                            .copied_directory_identities
                            .iter()
                            .map(|(path, identity)| {
                                (path.to_string_lossy().into_owned(), identity.clone())
                            })
                            .collect(),
                    ),
                    paths: sources_str,
                    target_dir: target_str,
                    old_path: None,
                    new_path: None,
                    created_files: Some(
                        locked
                            .created_files
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect(),
                    ),
                    created_dirs: Some(
                        locked
                            .created_dirs
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect(),
                    ),
                    overwritten_files: Some(
                        locked
                            .overwritten_files
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect(),
                    ),
                    moved_files: Some(
                        locked
                            .moved_files
                            .iter()
                            .map(|(s, d)| {
                                (
                                    s.to_string_lossy().into_owned(),
                                    d.to_string_lossy().into_owned(),
                                )
                            })
                            .collect(),
                    ),
                    trash_metadata_backups: Some(
                        locked
                            .trash_metadata_backups
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect(),
                    ),
                    moved_dirs: Some(
                        locked
                            .moved_dirs
                            .iter()
                            .map(|(s, d)| {
                                (
                                    s.to_string_lossy().into_owned(),
                                    d.to_string_lossy().into_owned(),
                                )
                            })
                            .collect(),
                    ),
                    copied_files: Some(
                        locked
                            .copied_files
                            .iter()
                            .map(|(s, d)| {
                                (
                                    s.to_string_lossy().into_owned(),
                                    d.to_string_lossy().into_owned(),
                                )
                            })
                            .collect(),
                    ),
                    copied_file_hashes: Some(
                        locked
                            .copied_file_hashes
                            .iter()
                            .map(|(path, hash)| (path.to_string_lossy().into_owned(), hash.clone()))
                            .collect(),
                    ),
                    shared_copies: Some(locked.shared_copies.clone()),
                    copied_file_identities: Some(
                        locked
                            .copied_file_identities
                            .iter()
                            .map(|(path, identity)| {
                                (path.to_string_lossy().into_owned(), *identity)
                            })
                            .collect(),
                    ),
                };

                let tx = match reach {
                    HistoryReach::Barrier
                    | HistoryReach::PortableBarrier
                    | HistoryReach::ClosedBarrier => {
                        Transaction::new(t_type, TransactionDetails::default())
                    }
                    // Nothing to redo from: the view of the archive is gone.
                    HistoryReach::UndoOnly if !agreement.used() => Transaction::new(
                        t_type,
                        TransactionDetails {
                            copied_files: Some(Vec::new()),
                            ..details
                        },
                    ),
                    HistoryReach::UndoOnly | HistoryReach::UndoAndRedo => {
                        Transaction::new(t_type, details)
                    }
                };
                history_manager.push(tx.with_reach(reach));
            }
        }
        let operation = &*locked;
        if matches!(operation.op_type, FileOpType::Copy | FileOpType::Move) {
            log::info!(target: "oxyde::copy_timing",
                "copy_operation_end op={} status={:?} wall_s={:.6} processed_bytes={} total_bytes={} processed_files={} total_files={} turbo_final={}",
                operation.id, operation.status, started_at.elapsed().as_secs_f64(), operation.processed_bytes,
                operation.total_bytes, operation.processed_files, operation.total_files, operation.turbo);
        } else if matches!(operation.op_type, FileOpType::Delete | FileOpType::Trash) {
            log::info!(target: "oxyde::delete_timing", "delete_operation_end op={} type={:?} status={:?} wall_s={:.6} processed_files={} total_files={} history_entries={} turbo_final={}",
                operation.id, operation.op_type, operation.status, started_at.elapsed().as_secs_f64(),
                operation.processed_files, operation.total_files, operation.deleted_items.len(), operation.turbo);
        }
    }
}

/// A copy from a phone is undone by removing it, and its source may be gone since. What a
/// transfer changed on a phone is not reversed.
pub(super) fn portable_reach(operation: &FileOperation) -> HistoryReach {
    use super::portable::{is_portable, reaches};
    let Some(destination) = &operation.destination else {
        return HistoryReach::UndoAndRedo;
    };
    if !reaches(&operation.sources, destination) {
        HistoryReach::UndoAndRedo
    } else if !is_portable(destination) && operation.op_type == FileOpType::Copy {
        HistoryReach::UndoOnly
    } else {
        HistoryReach::PortableBarrier
    }
}
