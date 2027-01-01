use super::checking::leaves_folders;
use super::decisions::Decisions;
use super::{
    FileOpType, FileOperation, FileOperationManager, OpStatus, OperationScheduler,
    ScheduledOperation,
};
use crate::models::HistoryManager;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Reserved paths indexed to tell, in linear time, whether others equal one, lie under one
/// or hold one: the lists can hold tens of thousands of files.
#[derive(Default)]
pub(super) struct PathSet {
    exact: HashSet<String>,
    /// Every folder above a path, up to its root.
    ancestors: HashSet<String>,
}

impl PathSet {
    fn new(paths: &[String]) -> Self {
        let mut ancestors = HashSet::new();
        for path in paths {
            for (index, _) in path.rmatch_indices('/') {
                let folder = &path[..index];
                if ancestors.contains(folder) {
                    // Those above it are there too.
                    break;
                }
                ancestors.insert(folder.to_owned());
            }
        }
        Self {
            exact: paths.iter().cloned().collect(),
            ancestors,
        }
    }

    fn overlaps(&self, others: &[String]) -> bool {
        others.iter().any(|path| {
            self.exact.contains(path.as_str())
                || self.ancestors.contains(path.as_str())
                || path
                    .match_indices('/')
                    .any(|(index, _)| self.exact.contains(&path[..index]))
        })
    }
}

/// What a path reserves.
struct Reserved {
    text: String,
    /// It is an archive, or lies in one, which `text` names.
    archived: bool,
}

fn reserved(path: &Path) -> Reserved {
    // Conservative lexical reservation only, not archive routing:
    // over-reserving an archive-named directory is safe and avoids
    // filesystem I/O while queue_operation_on runs on the UI thread.
    let archive = crate::utils::archive::split_virtual_path(&path.to_string_lossy());
    let archived = archive.is_some();
    let path = archive.map_or_else(|| path.to_path_buf(), |(archive, _)| archive);
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut parts = Vec::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                parts.pop();
            }
            // `\\?\C:\x` and `C:\x` reserve the same path.
            std::path::Component::Prefix(prefix) => parts.push(match prefix.kind() {
                std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter) => {
                    format!("{}:", char::from(letter))
                }
                std::path::Prefix::UNC(server, share)
                | std::path::Prefix::VerbatimUNC(server, share) => {
                    format!("//{}/{}", server.to_string_lossy(), share.to_string_lossy())
                }
                _ => prefix.as_os_str().to_string_lossy().into_owned(),
            }),
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    Reserved {
        text: parts.join("/").to_lowercase(),
        archived,
    }
}

/// Releases an operation's reservation and wakes the others, even if its task panics.
struct Reservation {
    scheduler: Arc<OperationScheduler>,
    id: String,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut waiting = self
            .scheduler
            .waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        waiting.remove(&self.id);
        drop(waiting);
        self.scheduler
            .running_paths
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.id);
        self.scheduler.changed.notify_waiters();
    }
}

impl OperationScheduler {
    pub(super) fn enqueue(&self, operation: Arc<Mutex<FileOperation>>, paths: Arc<Vec<String>>) {
        let id = operation.lock().unwrap().id.clone();
        self.waiting
            .lock()
            .unwrap()
            .insert(id, ScheduledOperation { operation, paths });
        self.changed.notify_waiters();
    }

    /// Waits for the turn of operation `id`, whose `paths` are then reserved.
    pub(super) async fn acquire(
        &self,
        id: &str,
        paths: &Arc<PathSet>,
    ) -> Option<tokio::sync::OwnedSemaphorePermit> {
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut waiting = self.waiting.lock().unwrap();
                let mut running = self.running_paths.lock().unwrap();
                let entry = waiting.get(id)?;
                let (stopped, parked) = {
                    let operation = entry.operation.lock().unwrap();
                    (
                        operation.cancel_flag.load(Ordering::Relaxed)
                            || FileOperationManager::is_final(&operation.status),
                        operation.pause_flag.load(Ordering::Relaxed) && !operation.resume_requested,
                    )
                };
                if stopped {
                    waiting.remove(id);
                    return None;
                }
                // Looking for the next one goes through all paths: only if this one can start.
                let can_start = !parked && self.slots.available_permits() > 0;
                let next = waiting
                    .iter()
                    .filter(|_| can_start)
                    .filter_map(|(candidate_id, entry)| {
                        let operation = entry.operation.lock().unwrap();
                        if operation.cancel_flag.load(Ordering::Relaxed)
                            || FileOperationManager::is_final(&operation.status)
                            || (operation.pause_flag.load(Ordering::Relaxed)
                                && !operation.resume_requested)
                            || running.iter().any(|(active_id, set)| {
                                active_id != candidate_id && set.overlaps(&entry.paths)
                            })
                        {
                            return None;
                        }
                        Some((
                            candidate_id.clone(),
                            (!operation.resume_requested, operation.sequence),
                        ))
                    })
                    .min_by_key(|(_, priority)| *priority)
                    .map(|(id, _)| id);
                if next.as_deref() == Some(id) {
                    if let Ok(permit) = self.slots.clone().try_acquire_owned() {
                        let entry = waiting.remove(id).unwrap();
                        let mut operation = entry.operation.lock().unwrap();
                        if operation.pause_flag.load(Ordering::Relaxed)
                            && !operation.resume_requested
                        {
                            drop(operation);
                            waiting.insert(id.to_string(), entry);
                        } else {
                            operation.pause_flag.store(false, Ordering::Relaxed);
                            operation.pause_clock(false);
                            operation.resume_requested = false;
                            operation.execution_started = true;
                            operation.status = if operation.started_at.is_some() {
                                OpStatus::Running
                            } else {
                                OpStatus::Calculating
                            };
                            running.insert(id.to_string(), paths.clone());
                            self.changed.notify_waiters();
                            return Some(permit);
                        }
                    }
                }
            }
            // All that lets an operation start tells so. Also observe permits released outside
            // this scheduler (e.g. shutdown).
            let _ = tokio::time::timeout(std::time::Duration::from_millis(500), notified).await;
        }
    }
}

impl FileOperationManager {
    /// Changes with each operation queued.
    pub fn times_queued(&self) -> u64 {
        self.next_sequence.load(Ordering::Relaxed)
    }

    pub fn queue_operation_on(
        &self,
        runtime: &tokio::runtime::Handle,
        history_manager: Arc<HistoryManager>,
        mut op: FileOperation,
    ) -> String {
        op.sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        if op.pause_flag.load(Ordering::Relaxed) {
            op.status = OpStatus::Paused;
        }
        let op_id = op.id.clone();
        let paths = Arc::new(Self::reserved_paths(&op));
        let op_arc = Arc::new(Mutex::new(op));

        {
            let mut ops = self.operations.lock().unwrap();

            // Cleanup: remove operations in final states if more than 50 records exist
            if ops.len() > 50 {
                let mut to_remove: Vec<(u64, String)> = ops
                    .iter()
                    .filter(|(_, op_arc)| {
                        let locked = op_arc.lock().unwrap();
                        matches!(
                            locked.status,
                            OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
                        )
                    })
                    .map(|(id, op)| (op.lock().unwrap().sequence, id.clone()))
                    .collect();
                to_remove.sort_by_key(|(sequence, _)| *sequence);
                for (_, id) in to_remove.into_iter().take(20) {
                    ops.remove(&id);
                }
            }

            let mut queued = op_arc.lock().unwrap();
            queued.promises.queued_in(&self.operations);
            drop(queued);
            ops.insert(op_id.clone(), op_arc.clone());
        }

        // Spawn background task
        let op_clone = op_arc.clone();
        let scheduler = self.scheduler.clone();
        let scheduled_id = op_id.clone();
        scheduler.enqueue(op_arc, paths.clone());

        runtime.spawn(async move {
            // Indexed once, off the thread that queued it.
            let reserved = Arc::new(PathSet::new(&paths));
            let Some(initial_permit) = scheduler.acquire(&scheduled_id, &reserved).await else {
                op_clone.lock().unwrap().status = OpStatus::Cancelled;
                return;
            };
            let _reservation = Reservation {
                scheduler: scheduler.clone(),
                id: scheduled_id.clone(),
            };
            let mut permit = Some(initial_permit);
            let operation = op_clone.clone();
            let mut execution = Box::pin(async move {
                // A Redo checked its paths and made its folders before queuing its copy.
                let redo = operation.lock().unwrap().redo_copy.is_some();
                let checked = match Self::check_representable(&operation) {
                    _ if redo => Ok(()),
                    Ok(()) => Self::check_queued_conflicts(operation.clone()).await,
                    Err(error) => Err(error),
                };
                match checked {
                    Ok(())
                        if !operation
                            .lock()
                            .unwrap()
                            .cancel_flag
                            .load(Ordering::Relaxed) =>
                    {
                        Self::execute_operation(history_manager, operation.clone()).await;
                    }
                    Ok(()) => operation.lock().unwrap().status = OpStatus::Cancelled,
                    Err(error) => {
                        let mut locked = operation.lock().unwrap();
                        locked.status = if locked.cancel_flag.load(Ordering::Relaxed) {
                            OpStatus::Cancelled
                        } else {
                            OpStatus::Error(error)
                        };
                    }
                }
            });
            loop {
                let notified = scheduler.changed.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                let should_release = {
                    let mut locked = op_clone.lock().unwrap();
                    if permit.is_some()
                        && locked.resume_requested
                        && !locked.cancel_flag.load(Ordering::Relaxed)
                    {
                        locked.pause_flag.store(false, Ordering::Relaxed);
                        locked.pause_clock(false);
                        locked.resume_requested = false;
                        locked.status = if locked.started_at.is_some() {
                            OpStatus::Running
                        } else {
                            OpStatus::Calculating
                        };
                    }
                    locked.pause_flag.load(Ordering::Relaxed)
                        && !locked.cancel_flag.load(Ordering::Relaxed)
                };
                if should_release && permit.is_some() {
                    // Keep path reservations while parked, but free execution capacity.
                    scheduler.enqueue(op_clone.clone(), paths.clone());
                    drop(permit.take());
                    scheduler.changed.notify_waiters();
                }
                if permit.is_none() {
                    let acquired = Box::pin(scheduler.acquire(&scheduled_id, &reserved));
                    match futures::future::select(execution.as_mut(), acquired).await {
                        futures::future::Either::Left(_) => break,
                        futures::future::Either::Right((Some(acquired), _)) => {
                            permit = Some(acquired);
                        }
                        futures::future::Either::Right((None, _)) => {
                            execution.await;
                            break;
                        }
                    }
                } else {
                    let changed = Box::pin(tokio::time::timeout(
                        std::time::Duration::from_millis(25),
                        notified,
                    ));
                    if matches!(
                        futures::future::select(execution.as_mut(), changed).await,
                        futures::future::Either::Left(_)
                    ) {
                        break;
                    }
                }
            }
            drop(permit);
            // `_reservation` releases the paths and wakes the others as it drops.
        });

        op_id
    }

    pub(super) fn reserved_paths(op: &FileOperation) -> Vec<String> {
        let destinations: Vec<PathBuf> = match (&op.op_type, &op.destination) {
            (FileOpType::Copy | FileOpType::Move, Some(destination)) => op
                .sources
                .iter()
                .filter_map(|source| {
                    let folder = op.folders.get(source).map(PathBuf::as_path);
                    let folder = destination.join(folder.unwrap_or_else(|| "".as_ref()));
                    source.file_name().map(|name| folder.join(name))
                })
                .collect(),
            (_, destination) => destination.iter().cloned().collect(),
        };
        // What is above a name is the same for thousands of files.
        let mut folders = HashMap::new();
        op.sources
            .iter()
            .chain(destinations.iter())
            .map(|path| {
                let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
                    return reserved(path).text;
                };
                let folder = folders
                    .entry(folder.as_os_str())
                    .or_insert_with(|| reserved(folder));
                if folder.archived {
                    // The whole archive.
                    folder.text.clone()
                } else if folder.text.is_empty() {
                    reserved(path).text
                } else {
                    format!("{}/{}", folder.text, name.to_string_lossy().to_lowercase())
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub(super) fn paths_overlap(left: &[String], right: &[String]) -> bool {
        PathSet::new(right).overlaps(left)
    }

    /// Names that are not valid Unicode are refused before any effect, except by the copies and
    /// moves between folders: the other operations rebuild paths from text and journal them as
    /// text, and an archive or a device names its files with text.
    fn check_representable(op: &Arc<Mutex<FileOperation>>) -> Result<(), String> {
        let (between, sources, destination) = {
            let locked = op.lock().unwrap();
            let between = matches!(locked.op_type, FileOpType::Copy | FileOpType::Move);
            (between, locked.sources.clone(), locked.destination.clone())
        };
        let paths: Vec<_> = sources
            .iter()
            .chain(&destination)
            .map(|path| crate::utils::path_text::encode(path))
            .collect();
        let checked = crate::models::error::UnrepresentablePathFailure::check(
            paths.iter().map(String::as_str),
        );
        match checked {
            Err(_) if between && !leaves_folders(&sources, destination.as_deref()) => Ok(()),
            checked => checked.map_err(|failure| failure.to_string()),
        }
    }

    async fn check_queued_conflicts(op: Arc<Mutex<FileOperation>>) -> Result<(), String> {
        let check = Arc::new(Mutex::new(op.lock().unwrap().check()));
        let (sources, destination, resolutions) = {
            let locked = op.lock().unwrap();
            // A retry leaves alone the files that came since the transfer it completes.
            if !matches!(locked.op_type, FileOpType::Copy | FileOpType::Move)
                || !locked.folders.is_empty()
            {
                return Ok(());
            }
            (
                locked
                    .sources
                    .iter()
                    .map(|path| crate::utils::path_text::encode(path))
                    .collect(),
                locked
                    .destination
                    .as_ref()
                    .map(|path| crate::utils::path_text::encode(path)),
                locked.resolutions.clone().unwrap_or_default(),
            )
        };
        let Some(destination) = destination else {
            return Ok(());
        };
        tokio::task::spawn_blocking(move || {
            // Only the names matter here: both trees are not walked again for their sizes.
            let checked = crate::commands::ops::conflicts_for(&check, sources, destination, false)
                .map_err(|error| error.to_string())?;
            let decisions = Decisions::new(Some(&resolutions), false);
            let settled = |path: &str| decisions.settle(&crate::utils::path_text::decode(path));
            if !checked
                .iter()
                .all(|conflict| settled(&conflict.source.path))
            {
                return Err(crate::models::error::DESTINATION_CHANGED.to_string());
            }
            Ok(())
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "tests/reserved_paths.rs"]
mod tests;
