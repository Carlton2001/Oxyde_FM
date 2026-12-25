use super::archives::archive_operations;
use super::{FileOperation, FileOperationManager, OpStatus, RestoreNormalPriority};
use crate::platform::{follow_turbo_priority, platform, ThreadPriority};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "windows")]
mod trash_batch;

impl FileOperationManager {
    #[doc(hidden)]
    pub fn perform_delete(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
    ) -> Result<(), String> {
        crate::systems::archive_recovery::scope(|| Self::perform_delete_scoped(op, sources))
    }
    fn perform_delete_scoped(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
    ) -> Result<(), String> {
        let (cancel_flag, pause_flag, turbo_flag) = {
            let locked = op.lock().unwrap();
            (
                locked.cancel_flag.clone(),
                locked.pause_flag.clone(),
                locked.turbo_flag.clone(),
            )
        };

        // Entries inside archives first.
        let Some(real_sources) = archive_operations().remove_entries(op, &sources)? else {
            return Ok(());
        };
        let (real_sources, portable) = super::portable::remove(op, real_sources);

        if real_sources.is_empty() {
            return portable;
        }

        // Deletion is counted per top-level item; a directory remains indeterminate
        // while the platform removes its contents.
        let total_items = real_sources.len();
        let current_index = Arc::new(AtomicUsize::new(0));
        let core_count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        // On Btrfs, concurrent removals are slower than one after the other.
        let parallel = real_sources
            .iter()
            .all(|source| platform().parallel_deletion(source));
        let concurrency = if parallel { core_count.clamp(2, 4) } else { 1 };
        // Turbo shares one budget: a single selected folder gets every worker
        // for its subfolders; several items split them. Fixed per item start.
        let tree_workers = (concurrency / total_items.min(concurrency)).max(1);

        let mut handles = Vec::with_capacity(concurrency.min(total_items));
        let real_sources_arc = Arc::new(real_sources);
        let processed_files_atomic = Arc::new(AtomicUsize::new(0));
        let error_captured = Arc::new(Mutex::new(None));
        let failures_captured: Arc<Mutex<Vec<(usize, String)>>> = Arc::new(Mutex::new(Vec::new()));

        {
            let mut locked = op.lock().unwrap();
            locked.total_files = total_items;
            locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
                OpStatus::Paused
            } else {
                OpStatus::Running
            };
        }

        // Never sent on: it disconnects when the last worker ends, even by a panic.
        let (working, ended) = std::sync::mpsc::channel::<()>();
        let idle = Arc::new(super::idle_workers::IdleWorkers::default());

        for thread_idx in 0..concurrency.min(total_items) {
            let working = working.clone();
            let sources = real_sources_arc.clone();
            let processed_files = processed_files_atomic.clone();
            let cancel = cancel_flag.clone();
            let pause = pause_flag.clone();
            let turbo = turbo_flag.clone();
            let idx = current_index.clone();
            let idle = idle.clone();
            let failures = failures_captured.clone();
            let operation = op.clone();

            let handle = std::thread::spawn(move || {
                let _working = working;
                let _priority_guard = RestoreNormalPriority;

                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }

                    let is_turbo = turbo.load(Ordering::Relaxed);
                    follow_turbo_priority(is_turbo, ThreadPriority::High);

                    if !is_turbo && thread_idx > 0 {
                        if idx.load(Ordering::Relaxed) >= total_items || idle.wait() {
                            break;
                        }
                        continue;
                    }

                    let i = idx.fetch_add(1, Ordering::Relaxed);
                    if i >= total_items {
                        idle.end();
                        break;
                    }

                    let src = &sources[i];
                    operation.lock().unwrap().current_file =
                        Some(src.to_string_lossy().into_owned());

                    while pause.load(Ordering::Relaxed) {
                        if cancel.load(Ordering::Relaxed) {
                            return Ok(());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }

                    operation.lock().unwrap().item_started(src);
                    let workers = if turbo.load(Ordering::Relaxed) {
                        tree_workers
                    } else {
                        1
                    };
                    let res = crate::systems::path_parents::remove(src, workers, &|| {
                        while pause.load(Ordering::Relaxed) {
                            if cancel.load(Ordering::Relaxed) {
                                return Err(std::io::Error::new(
                                    std::io::ErrorKind::Interrupted,
                                    "Operation cancelled",
                                ));
                            }
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        if cancel.load(Ordering::Relaxed) {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "Operation cancelled",
                            ));
                        }
                        follow_turbo_priority(turbo.load(Ordering::Relaxed), ThreadPriority::High);
                        Ok(())
                    });

                    let res = match res {
                        Err(error)
                            if error.kind() == std::io::ErrorKind::NotFound
                                && still_listed(src) =>
                        {
                            Err(std::io::Error::other(
                                crate::models::error::ITEM_LISTED_BUT_UNREACHABLE,
                            ))
                        }
                        res => res,
                    };
                    // An item already gone is deleted too: it counts as done, not left unprocessed.
                    let succeeded = res.as_ref().map_or_else(
                        |error| error.kind() == std::io::ErrorKind::NotFound,
                        |_| true,
                    );
                    if let Err(e) = res {
                        if e.kind() == std::io::ErrorKind::Interrupted
                            && cancel.load(Ordering::Relaxed)
                        {
                            return Ok(());
                        }
                        if e.kind() != std::io::ErrorKind::NotFound {
                            // Keep going: one refused item must not leave the rest undeleted.
                            log::warn!(target: super::FILE_OPS_LOG_TARGET, "delete_item_failed path={src:?} error={e}");
                            let failure = match e.kind() {
                                std::io::ErrorKind::PermissionDenied => {
                                    crate::models::error::DeleteAccessDenied {
                                        path: src.to_string_lossy().into_owned(),
                                    }
                                    .to_string()
                                }
                                std::io::ErrorKind::StorageFull if total_items == 1 => {
                                    "error_disk_full".to_string()
                                }
                                _ => format!("Failed to delete {:?}: {}", src, e),
                            };
                            failures.lock().unwrap().push((i, failure));
                            operation.lock().unwrap().item_failed(src);
                            processed_files.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                    }

                    if succeeded {
                        operation.lock().unwrap().item_complete(src);
                    }
                    processed_files.fetch_add(1, Ordering::Relaxed);
                }

                Ok::<(), String>(())
            });
            handles.push(handle);
        }

        // Publish progress every 300 ms, but notice the end at once.
        drop(working);
        let mut last_progress = std::time::Instant::now();
        while ended.recv_timeout(std::time::Duration::from_millis(20))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            if cancel_flag.load(Ordering::Relaxed) || error_captured.lock().unwrap().is_some() {
                break;
            }
            if last_progress.elapsed() >= std::time::Duration::from_millis(300) {
                op.lock().unwrap().processed_files = processed_files_atomic.load(Ordering::Relaxed);
                last_progress = std::time::Instant::now();
            }
        }

        for handle in handles {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    error_captured.lock().unwrap().get_or_insert(error);
                }
                Err(_) => {
                    error_captured
                        .lock()
                        .unwrap()
                        .get_or_insert("Delete worker panicked".to_string());
                }
            }
        }

        // A small deletion can finish before the first periodic progress update.
        op.lock().unwrap().processed_files = processed_files_atomic.load(Ordering::Relaxed);

        // Check if any error was captured
        if let Some(e) = error_captured.lock().unwrap().clone() {
            return Err(e);
        }
        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(());
        }
        // Report failures in selection order, whichever worker hit them first.
        let mut failures = std::mem::take(&mut *failures_captured.lock().unwrap());
        failures.sort_by_key(|(index, _)| *index);
        crate::models::error::DeleteBatchFailure::summarize(
            total_items,
            failures.into_iter().map(|(_, failure)| failure).collect(),
        )
        .and(portable)
    }

    pub(super) fn perform_trash(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
    ) -> Result<(), String> {
        let (cancel_flag, pause_flag, turbo_flag) = {
            let locked = op.lock().unwrap();
            (
                locked.cancel_flag.clone(),
                locked.pause_flag.clone(),
                locked.turbo_flag.clone(),
            )
        };

        // The interface asks for a permanent deletion instead: nothing goes unasked.
        if sources
            .iter()
            .any(|path| super::portable::is_portable(path))
        {
            return Err("A portable device has no trash".into());
        }
        // Entries inside archives first: the Recycle Bin cannot take them.
        let Some(real_sources) = archive_operations().remove_entries(op, &sources)? else {
            return Ok(());
        };

        if real_sources.is_empty() {
            return Ok(());
        }

        {
            let mut locked = op.lock().unwrap();
            locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
                OpStatus::Paused
            } else {
                OpStatus::Running
            };
            locked.total_files = real_sources.len();
        }

        #[cfg(target_os = "windows")]
        let selection_started = std::time::Instant::now();
        #[cfg(target_os = "windows")]
        let (selected, refused) = {
            // A root that cannot be opened (access denied, in use) must not block the others.
            let mut selected = Vec::new();
            let mut refused = Vec::new();
            for path in &real_sources {
                Self::archive_checkpoint(op)?;
                match crate::systems::history_delete::PreparedDelete::new(path) {
                    Ok(entry) => selected.push(entry),
                    Err(error) => {
                        log::warn!(target: super::FILE_OPS_LOG_TARGET, "trash_prepare_failed path={path:?} error={error}");
                        let mut locked = op.lock().unwrap();
                        locked.item_failed(path);
                        locked.processed_files += 1;
                        refused.push(error.to_string());
                    }
                }
            }
            (selected, refused)
        };
        // Items inside a selected folder go to the Recycle Bin with it.
        #[cfg(target_os = "windows")]
        let (selected, covered) = {
            let requested: Vec<_> = selected
                .iter()
                .map(|entry| entry.path().to_path_buf())
                .collect();
            let selected = crate::systems::history_delete::collapse_roots(selected);
            let kept: std::collections::HashSet<_> = selected
                .iter()
                .map(|entry| entry.path().to_path_buf())
                .collect();
            (
                selected,
                requested
                    .into_iter()
                    .filter(|path| !kept.contains(path))
                    .collect::<Vec<_>>(),
            )
        };
        #[cfg(target_os = "windows")]
        log::info!(target: "oxyde::delete_timing", "trash_selection op={} selected={} wall_s={:.6}",
            op.lock().unwrap().id, selected.len(), selection_started.elapsed().as_secs_f64());
        #[cfg(target_os = "windows")]
        let real_sources = selected
            .iter()
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<_>>();
        #[cfg(target_os = "windows")]
        let refused_count = refused.len();
        #[cfg(not(target_os = "windows"))]
        let refused_count = 0;
        op.lock().unwrap().total_files = real_sources.len() + refused_count;
        #[cfg(target_os = "windows")]
        {
            let result = Self::perform_selected_trash(
                op,
                selected,
                refused,
                crate::platform::ShellDeleteControl {
                    cancel: cancel_flag,
                    pause: pause_flag,
                    turbo: turbo_flag,
                },
            );
            let mut locked = op.lock().unwrap();
            for path in &covered {
                locked.item_covered(path);
            }
            result
        }
        #[cfg(not(target_os = "windows"))]
        {
            // A refused item must not prevent the rest of the selection from being trashed.
            let mut failures = Vec::new();
            for source in &real_sources {
                if cancel_flag.load(Ordering::Relaxed) {
                    return Ok(());
                }
                while pause_flag.load(Ordering::Relaxed) {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                follow_turbo_priority(turbo_flag.load(Ordering::Relaxed), ThreadPriority::Normal);
                op.lock().unwrap().current_file = Some(source.to_string_lossy().into_owned());
                op.lock().unwrap().item_started(source);
                // Each entry is journaled as it reaches the trash: Undo restores those even
                // when another item fails.
                let outcome = platform().shell_delete_tracked(source, None);
                let mut locked = match outcome.error {
                    None if outcome.completed => {
                        let mut locked = op.lock().unwrap();
                        locked.deleted_items.extend(outcome.effects);
                        locked.item_complete(source);
                        locked
                    }
                    failure => {
                        let failure =
                            failure.unwrap_or_else(|| "Missing completion receipt".into());
                        log::warn!(target: super::FILE_OPS_LOG_TARGET, "trash_item_failed path={source:?} error={failure}");
                        let mut locked = op.lock().unwrap();
                        locked.item_failed(source);
                        failures.push(failure);
                        locked
                    }
                };
                locked.processed_files += 1;
            }
            if cancel_flag.load(Ordering::Relaxed) {
                return Ok(());
            }
            crate::models::error::DeleteBatchFailure::summarize(real_sources.len(), failures)
        }
    }
}

/// An item reported missing that its folder still lists cannot be reached by name: seen
/// from Windows, a WSL link to a missing target opens as its absent target.
fn still_listed(path: &std::path::Path) -> bool {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    std::fs::read_dir(parent)
        .is_ok_and(|entries| entries.flatten().any(|entry| entry.file_name() == name))
}
