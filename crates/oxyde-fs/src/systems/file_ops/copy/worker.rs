use super::super::device_conversion;
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::idle_workers::IdleWorkers;
use super::super::left_out::{self, After, Device};
use super::super::questions::FailedStep;
use super::super::{
    FileOperation, FileOperationManager, RestoreNormalPriority, FILE_OPS_LOG_TARGET,
};
use crate::models::content::{CopiedContent, SharedCopy};
use crate::models::error::MOVED_COPY_GONE;
use crate::platform::{follow_turbo_priority, platform, ProtectedChange, ThreadPriority};
use crate::systems::archive_move_sources::ArchiveMoveSources;
use crate::systems::copied_source::CopiedSource;
use crate::systems::copy_durability::Pending;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_copy::CopiedFile;
use crate::systems::given_names::GivenNames;
use crate::systems::source_reading::Compare;
use crate::systems::source_selection::SelectedFile;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub(super) struct CopyWorkerInputs {
    pub(super) thread_idx: usize,
    pub(super) num_tasks: usize,
    pub(super) is_move: bool,
    pub(super) files: Arc<Vec<(SelectedFile, PathBuf, bool)>>,
    pub(super) names: GivenNames,
    pub(super) processed_bytes: Arc<AtomicU64>,
    pub(super) processed_files: Arc<AtomicUsize>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) pause: Arc<AtomicBool>,
    pub(super) turbo: Arc<AtomicBool>,
    pub(super) idx: Arc<AtomicUsize>,
    pub(super) idle: Arc<IdleWorkers>,
    pub(super) error_share: Arc<Mutex<Option<String>>>,
    pub(super) operation: Arc<Mutex<FileOperation>>,
    pub(super) destination_tree: Arc<DestinationTree>,
    pub(super) deferred_moves: Option<Arc<Mutex<ArchiveMoveSources>>>,
    pub(super) recovery_target: Option<PathBuf>,
    pub(super) copy_stages: Arc<crate::systems::copy_stages::CopyStages>,
    /// Volumes the operation flushes once its copies are done.
    pub(super) durability: Arc<Pending>,
    pub(super) failures: Failures,
}

/// A file to copy: as planned, or once more.
#[derive(Default)]
struct Turn {
    index: usize,
    /// The file as it is now, which the user asked to try again.
    file: Option<SelectedFile>,
    /// Another name, when another program took the one it was given.
    destination: Option<PathBuf>,
    /// The room promised for it is no longer counted.
    begun: bool,
}

/// What a copy recorded was for.
#[derive(Clone, Copy)]
pub(super) struct Transferred {
    pub(super) is_move: bool,
    pub(super) replaces: bool,
    /// An archive's rebuild removes its source, once published.
    pub(super) deferred: bool,
}

/// A move's copy kept, whose source waits for the copy to reach the device.
pub(super) struct WaitingMove {
    pub(super) source: PathBuf,
    pub(super) destination: PathBuf,
    pub(super) held: CopiedSource,
    pub(super) output: CopiedFile,
    /// Only an administrator may remove the source.
    pub(super) closed: bool,
    /// The source, removed already.
    pub(super) gone: bool,
    /// Its name, over the file it replaced, owes a flush of its own.
    pub(super) name_owed: bool,
}

impl WaitingMove {
    /// Verifies then removes the source.
    fn finish(
        &mut self,
        failures: &Failures,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        if self.gone {
            return Ok(());
        }
        if !self.closed {
            return self.held.remove_copied(&self.output, &mut || checkpoint());
        }
        let change = ProtectedChange::Remove { item: &self.source };
        let side = failures
            .administrator(change)
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let removal = self.held.release(&self.output, &mut || checkpoint());
        removal
            .and_then(|removal| {
                let mut left = side.remove_files(vec![removal.clone()], &Arc::default());
                let removed = failures.agreement().outcome(left.pop()).map(drop);
                self.held.settle(&removal.file, removed)
            })
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied => failures.agreement().refusal(error.into()),
                _ => error,
            })
    }
}

/// Has the copy `output`, which replaced a file, reach its device under its new name before its
/// source goes: it was flushed under another one. Whether that takes a flush of its own, rather
/// than that of `volumes`.
pub(super) fn owe_name(volumes: &Pending, output: &CopiedFile) -> io::Result<bool> {
    if !platform().flushes_names_together(&output.file) {
        return Ok(true);
    }
    volumes.record(&output.file).map(|()| false)
}

/// Moves whose copies are flushed together, then whose sources are removed.
pub(super) struct MoveBatch {
    moves: std::collections::VecDeque<WaitingMove>,
    pub(super) volumes: Pending,
    bytes: u64,
    started: Option<std::time::Instant>,
}

impl MoveBatch {
    /// Bounded so a stop leaves few duplicates and sources are not held long.
    const FILES: usize = 32;
    const BYTES: u64 = 256 << 20;
    const AGE: std::time::Duration = std::time::Duration::from_secs(1);

    pub(super) fn new(volumes: Pending) -> Self {
        Self {
            moves: Default::default(),
            volumes,
            bytes: 0,
            started: None,
        }
    }

    /// Whether `output` takes a flush of its own, as `owe_name` tells.
    pub(super) fn owe_name(&self, output: &CopiedFile) -> io::Result<bool> {
        owe_name(&self.volumes, output)
    }

    /// Waits until the device has the copies of the batch, and the disk the notes emptied for
    /// them: after a power cut, the next start would remove the copy that one still names.
    fn flush(&self, destination_tree: &DestinationTree) -> io::Result<()> {
        self.volumes
            .flush_in(|flush| destination_tree.each_folder(flush))?;
        for waiting in self.moves.iter().filter(|waiting| waiting.name_owed) {
            waiting.output.sync_name()?;
        }
        crate::systems::staging_journal::settle_spares()
    }

    pub(super) fn push(&mut self, waiting: WaitingMove) {
        let length = waiting.output.file.metadata();
        self.bytes += length.map_or(0, |metadata| metadata.len());
        self.started.get_or_insert_with(std::time::Instant::now);
        self.moves.push_back(waiting);
    }

    /// Removes together the sources that only an administrator may remove. What refuses is
    /// left to be asked about in turn.
    fn remove_closed(&mut self, failures: &Failures, checkpoint: &dyn Fn() -> io::Result<()>) {
        let mut released = Vec::new();
        let mut removals = Vec::new();
        let mut side = None;
        for waiting in self.moves.iter_mut().filter(|waiting| waiting.closed) {
            let change = ProtectedChange::Remove {
                item: &waiting.source,
            };
            side = failures.administrator(change);
            if side.is_none() {
                break;
            }
            match waiting.held.release(&waiting.output, &mut || checkpoint()) {
                Ok(removal) => {
                    removals.push(removal);
                    released.push(waiting);
                }
                Err(error) => log::info!("{} waits: {error}", waiting.source.display()),
            }
        }
        // A pause while the last ones were let go left time for the copies of the first ones.
        let there: Vec<_> = released
            .iter()
            .map(|waiting| match waiting.output.at_its_destination() {
                Ok(true) => Ok(()),
                Ok(false) => Err(io::Error::other(MOVED_COPY_GONE)),
                Err(error) => Err(error),
            })
            .collect();
        let going = removals.iter().zip(&there);
        let going = going.filter(|(_, there)| there.is_ok());
        let going: Vec<_> = going.map(|(removal, _)| removal.clone()).collect();
        // One that would be asked about is released again on its own.
        let outcomes = match side {
            Some(side) => side.remove_files(going, &Arc::default()),
            None => Vec::new(),
        };
        let mut outcomes = outcomes.into_iter();
        for ((waiting, removal), there) in released.into_iter().zip(removals).zip(there) {
            let settled = match there {
                Ok(()) => {
                    let removed = failures.agreement().outcome(outcomes.next()).map(drop);
                    waiting.held.settle(&removal.file, removed)
                }
                Err(error) => waiting.held.keep(&removal.file).and(Err(error)),
            };
            match settled {
                Ok(()) => waiting.gone = true,
                Err(error) => log::info!("{} stays: {error}", waiting.source.display()),
            }
        }
    }

    pub(super) fn full(&self) -> bool {
        self.moves.len() >= Self::FILES
            || self.bytes >= Self::BYTES
            || self
                .started
                .is_some_and(|started| started.elapsed() >= Self::AGE)
    }
}

impl FileOperationManager {
    pub(super) fn run_copy_worker(inputs: CopyWorkerInputs) -> Result<(), String> {
        let CopyWorkerInputs {
            thread_idx,
            num_tasks,
            is_move,
            files,
            names,
            processed_bytes,
            processed_files,
            cancel,
            pause,
            turbo,
            idx,
            idle,
            error_share,
            operation,
            destination_tree,
            deferred_moves,
            recovery_target,
            copy_stages,
            durability,
            failures,
        } = inputs;
        let _stages = crate::systems::copy_stages::Scope::enter(Some(copy_stages.clone()));

        let _timing_context = crate::systems::copy_diagnostics::WorkerScope::enter(
            operation.lock().unwrap().id.clone(),
            thread_idx,
        );

        let _priority_guard = RestoreNormalPriority;
        let views: Vec<PathBuf> = {
            let operation = operation.lock().unwrap();
            let views = operation.archive_path_mappings.iter();
            views.map(|(root, _)| root.clone()).collect()
        };
        let from_view = !views.is_empty();
        let device = files
            .first()
            .and_then(|(file, _, _)| Device::holding(file.path()));
        let mut batch = MoveBatch::new(durability.another());
        let stopped = || cancel.load(Ordering::Relaxed) || error_share.lock().unwrap().is_some();
        // Stops on cancellation or another worker's failure; waits during a pause.
        let checkpoint = || loop {
            if stopped() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "Operation cancelled",
                ));
            }
            if !pause.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };

        // A wait for the user holds no copy whose source still has to go.
        let finish_batch = |batch: &mut MoveBatch| {
            let finished = Self::finish_moves(
                batch,
                &destination_tree,
                &operation,
                &processed_files,
                &checkpoint,
                &failures,
                &stopped,
            );
            finished.inspect_err(|message| {
                error_share.lock().unwrap().get_or_insert(message.clone());
            })
        };

        let result = (|| -> Result<(), String> {
            let mut again: Option<Turn> = None;
            loop {
                // A failed worker ends the batch: idle workers would otherwise wait for
                // items that nobody takes any more.
                if stopped() {
                    break;
                }

                let is_turbo = turbo.load(Ordering::Relaxed);
                follow_turbo_priority(is_turbo, ThreadPriority::Normal);

                // Normal mode keeps one worker active; fast mode can use the
                // extra workers selected for a large batch of small files.
                if !is_turbo && thread_idx > 0 && again.is_none() {
                    // No source waits for a turn that may be long in coming.
                    finish_batch(&mut batch)?;
                    if idx.load(Ordering::Relaxed) >= num_tasks || idle.wait() {
                        break;
                    }
                    continue;
                }

                let Turn {
                    index: i,
                    file: reselected,
                    destination: renamed,
                    begun,
                } = again.take().unwrap_or_else(|| Turn {
                    index: idx.fetch_add(1, Ordering::Relaxed),
                    ..Turn::default()
                });
                if i >= num_tasks {
                    break;
                }

                // Cancelled, or ended by another worker's failure.
                if checkpoint().is_err() {
                    return Ok(());
                }

                let begun = std::cell::Cell::new(begun);
                let (planned, dest, replace_existing) = &files[i];
                let dest = renamed.as_ref().unwrap_or(dest);
                let selected = reselected.as_ref().unwrap_or(planned);
                let src = selected.path();
                let retry = |next: Next| {
                    let current = (next == Next::Again).then(|| selected.again())?;
                    operation
                        .lock()
                        .unwrap()
                        .resized(selected.size, current.size);
                    Some(Turn {
                        index: i,
                        file: Some(current),
                        destination: renamed.clone(),
                        begun: begun.get(),
                    })
                };
                operation.lock().unwrap().item_started(src);
                operation.lock().unwrap().current_file = Some(src.to_string_lossy().into_owned());

                let prepare_started = std::time::Instant::now();
                let destination_parents = destination_tree
                    .file_parents(
                        dest,
                        &mut || Self::archive_checkpoint(&operation).map_err(std::io::Error::other),
                        &mut |created| {
                            Self::record_created_copy_directory(
                                &operation,
                                &destination_tree,
                                created,
                                is_move,
                            )
                        },
                    )
                    .map_err(|e| format!("Cannot hold destination {:?}: {e}", dest))?;
                #[cfg(all(target_os = "windows", not(test)))]
                {
                    Self::archive_checkpoint(&operation)?;
                    Self::verify_archive_item(
                        &operation,
                        dest.parent().ok_or("Missing copy parent")?,
                        destination_parents.directory(),
                    )
                    .map_err(|e| e.to_string())?;
                }

                let destination_prepare = prepare_started.elapsed();
                let source_started = std::time::Instant::now();
                // An archive's rebuild keeps the source and its copy open until published.
                let kept = deferred_moves
                    .is_some()
                    .then(|| {
                        let room = destination_tree.room();
                        Ok::<_, std::io::Error>([room.keep()?, room.keep()?])
                    })
                    .transpose()
                    .map_err(|error| error.to_string())?;
                // Goes on without a file its device does not give, or that the user skips; ends
                // the batch otherwise.
                let failed = |batch: &mut MoveBatch,
                              error: std::io::Error,
                              message: String,
                              received: Option<u64>,
                              change: Option<ProtectedChange<'_>>| {
                    // Left out before it was begun: its room is promised no more.
                    let left_out = |next: Next| {
                        if next == Next::LeftOut && !begun.get() {
                            operation.lock().unwrap().promises.begin(selected.size);
                        }
                        next
                    };
                    // A selection can gather files of several devices.
                    let other = match &device {
                        Some(device) if device.holds(src) => None,
                        _ => Device::holding(src),
                    };
                    let device = other
                        .as_ref()
                        .or(device.as_ref().filter(|it| it.holds(src)));
                    let after = device.map_or(After::Stop, |device| {
                        left_out::after(&error, || device.answers())
                    });
                    processed_bytes.fetch_sub(received.unwrap_or_default(), Ordering::Relaxed);
                    // A full volume tells the room that the rest needs.
                    operation.lock().unwrap().processed_bytes =
                        processed_bytes.load(Ordering::Relaxed);
                    let message = match after {
                        After::Others if !from_view => {
                            let mut operation = operation.lock().unwrap();
                            let folder = left_out::folder_in(destination_tree.path(), dest);
                            operation.leave_out(src, folder, selected.size, message);
                            drop(operation);
                            return Ok(left_out(Next::LeftOut));
                        }
                        After::Gone => {
                            log::warn!("Device lost: {message}");
                            crate::models::error::PORTABLE_DEVICE_GONE.to_string()
                        }
                        After::Others | After::Stop => {
                            if failures.will_wait(&error) && !stopped() {
                                finish_batch(batch)?;
                            }
                            let failure = Failure {
                                step: if is_move {
                                    FailedStep::Move
                                } else {
                                    FailedStep::Copy
                                },
                                source: src,
                                destination: dest,
                                reading: received.is_none(),
                                size: selected.size,
                                others: failures.several(),
                                refusal: Refusal::new(error, message),
                                change,
                            };
                            match failures.decide(failure, &stopped) {
                                Ok(next) => return Ok(left_out(next)),
                                Err(message) => message,
                            }
                        }
                    };
                    error_share.lock().unwrap().get_or_insert(message.clone());
                    Err(message)
                };
                let removal = (is_move && deferred_moves.is_none())
                    .then_some(ProtectedChange::Remove { item: src });
                let closed = removal.is_some_and(|it| failures.administrator(it).is_some());
                let source_guard = if is_move || deferred_moves.is_some() {
                    let opened = if closed {
                        CopiedSource::open_to_read(selected)
                    } else {
                        CopiedSource::open_selected(selected).and_then(|source| {
                            // Refused before its copy, which would be left beside it.
                            let stays = !views.iter().any(|root| src.starts_with(root));
                            let stays = stays.then(|| source.stays());
                            stays.flatten().map_or(Ok(source), Err)
                        })
                    };
                    match opened {
                        Ok(source) => Some(source),
                        Err(error) => {
                            let message = format!("Cannot hold move source {:?}: {error}", src);
                            let message = device_conversion::explain(message, &error, src);
                            let change = removal.filter(|_| !closed);
                            again = retry(failed(&mut batch, error, message, None, change)?);
                            continue;
                        }
                    }
                } else {
                    None
                };
                let copy_source = if source_guard.is_none() {
                    match selected.open_copy() {
                        Ok(source) => Some(source),
                        Err(error) => {
                            let message = format!("Cannot hold copy source {:?}: {error}", src);
                            let message = device_conversion::explain(message, &error, src);
                            again = retry(failed(&mut batch, error, message, None, None)?);
                            continue;
                        }
                    }
                } else {
                    None
                };
                let source_file = source_guard
                    .as_ref()
                    .map(|source| source.file())
                    .or_else(|| copy_source.as_ref().map(|(_, file)| file))
                    .expect("selected copy source is held");
                let source_parents = source_guard
                    .as_ref()
                    .map(|source| source.parents())
                    .or_else(|| copy_source.as_ref().map(|(parents, _)| parents));
                let resolved_source = selected.resolved_path();
                log::debug!(target: "oxyde::copy_timing",
                "copy_prepare op={} worker={} source={:?} destination_parent_s={:.6} source_open_s={:.6}",
                operation.lock().unwrap().id, thread_idx, src,
                destination_prepare.as_secs_f64(), source_started.elapsed().as_secs_f64());
                let mut copied = 0;
                // A replacement is flushed before its rename over the file it replaces.
                let deferral = (!*replace_existing).then(crate::systems::copy_durability::defer);
                // A network source would cross the network again; a move accepts it, as it
                // removes the source.
                let compare = if deferred_moves.is_some() {
                    Compare::No
                } else if source_guard.is_some() {
                    Compare::Move
                } else if platform().on_network(source_file) {
                    copy_stages.read_back_alone();
                    Compare::No
                } else if from_view {
                    Compare::View
                } else {
                    Compare::Copy
                };
                if !begun.replace(true) {
                    operation.lock().unwrap().promises.begin(selected.size);
                }
                let output = crate::systems::file_copy::copy_with_parents_observed(
                    &resolved_source,
                    dest,
                    *replace_existing,
                    Some(source_file),
                    source_parents,
                    destination_parents,
                    &mut |bytes| {
                        #[cfg(test)]
                        {
                            let id = operation.lock().unwrap().id.clone();
                            super::super::item_outcomes::copy_progress_test_hook(&id, src, bytes);
                            left_out::pretended::read(src, bytes)?;
                            super::super::space::pretended::written(dest, bytes)?;
                        }
                        processed_bytes.fetch_add(bytes.saturating_sub(copied), Ordering::Relaxed);
                        copied = bytes;
                        let mut pause_timer = None;
                        loop {
                            if cancel.load(Ordering::Relaxed)
                                || error_share.lock().unwrap().is_some()
                            {
                                return Err(std::io::Error::new(
                                    std::io::ErrorKind::Interrupted,
                                    "Operation cancelled",
                                ));
                            }
                            follow_turbo_priority(
                                turbo.load(Ordering::Relaxed),
                                ThreadPriority::Normal,
                            );
                            if !pause.load(Ordering::Relaxed) {
                                break;
                            }
                            pause_timer.get_or_insert_with(|| {
                                crate::systems::copy_diagnostics::Timer::start(
                                    crate::systems::copy_diagnostics::Phase::Pause,
                                )
                            });
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        Ok(())
                    },
                    Some(&mut || {
                        #[cfg(all(target_os = "windows", not(test)))]
                        {
                            Self::remove_archive_replacement(&operation, dest)
                        }
                        #[cfg(any(not(target_os = "windows"), test))]
                        {
                            Ok(false)
                        }
                    }),
                    // Compressed later into the archive, read in order.
                    deferred_moves.is_some(),
                    compare,
                );
                let mut output = match output {
                    Ok(output) => output,
                    Err(error) => {
                        if let Some(next) =
                            Self::another_name(&operation, &names, (src, dest), &error)
                        {
                            drop((source_guard, copy_source));
                            processed_bytes.fetch_sub(copied, Ordering::Relaxed);
                            again = Some(Turn {
                                index: i,
                                file: reselected,
                                destination: Some(next),
                                begun: true,
                            });
                            continue;
                        }
                        let message = match error.kind() {
                            std::io::ErrorKind::PermissionDenied => "error_access_denied".into(),
                            std::io::ErrorKind::StorageFull => "error_disk_full".into(),
                            _ => {
                                let message =
                                    format!("Cannot copy {:?} to {:?}: {error}", src, dest);
                                device_conversion::explain(message, &error, src)
                            }
                        };
                        // The user may have to repair it: nothing holds it meanwhile.
                        drop((source_guard, copy_source));
                        again = retry(failed(&mut batch, error, message, Some(copied), None)?);
                        continue;
                    }
                };
                let moving = source_guard.is_some() && deferred_moves.is_none();
                // Its archive is written again without it once `durability` is flushed.
                let leaves_archive =
                    deferred_moves.is_some() && !views.iter().any(|root| dest.starts_with(root));
                let recorded = if moving && *replace_existing {
                    batch.owe_name(&output)
                } else if leaves_archive && *replace_existing {
                    owe_name(&durability, &output).and_then(|alone| {
                        if alone {
                            output.sync_name()?;
                        }
                        Ok(false)
                    })
                } else if deferral.as_ref().is_some_and(|deferral| deferral.left()) {
                    let volumes = if moving { &batch.volumes } else { &*durability };
                    volumes.record(&output.file).map(|()| false)
                } else {
                    Ok(false)
                };
                let name_owed = recorded.map_err(|error| {
                    let message = format!("Cannot hold the volume of {:?}: {error}", dest);
                    error_share.lock().unwrap().get_or_insert(message.clone());
                    message
                })?;
                drop(deferral);
                // Capture from the published output's retained handle, before
                // it is dropped or a pathname can be substituted.
                if let Some(target) = &recovery_target {
                    crate::systems::archive_recovery::published(target);
                }
                #[cfg(all(target_os = "windows", not(test)))]
                Self::capture_archive_creation(&operation, dest, &output.file, false)
                    .map_err(|error| error.to_string())?;
                Self::record_copy(
                    &operation,
                    (src, dest),
                    &output,
                    Transferred {
                        is_move,
                        replaces: *replace_existing,
                        deferred: deferred_moves.is_some(),
                    },
                );
                if let Some(mut source) = source_guard {
                    source.read_beside_copy(output.source.take());
                    if let (Some(moves), Some(kept)) = (&deferred_moves, kept) {
                        moves.lock().unwrap().record(
                            src.to_path_buf(),
                            dest.clone(),
                            source,
                            output,
                            kept,
                        );
                        processed_files.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    batch.push(WaitingMove {
                        source: src.to_path_buf(),
                        destination: dest.clone(),
                        held: source,
                        output,
                        closed,
                        gone: false,
                        name_owed,
                    });
                    if batch.full() {
                        finish_batch(&mut batch)?;
                    }
                    continue;
                }
                processed_files.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        })();
        idle.end();
        // Copies already kept still lose their source, stopped or not: once flushed,
        // removing it completes the move as the user asked.
        let finished = Self::finish_moves(
            &mut batch,
            &destination_tree,
            &operation,
            &processed_files,
            &|| loop {
                if cancel.load(Ordering::Relaxed)
                    || error_share.lock().unwrap().is_some()
                    || !pause.load(Ordering::Relaxed)
                {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            },
            &failures,
            &stopped,
        )
        .and_then(|()| {
            // What left an archive is removed from it after this thread has ended.
            if deferred_moves.is_none() {
                return Ok(());
            }
            crate::systems::staging_journal::settle_spares()
                .map_err(|error| format!("Cannot write the moved files to their device: {error}"))
        })
        .inspect_err(|message| {
            error_share.lock().unwrap().get_or_insert(message.clone());
        });
        result.and(finished)
    }

    /// Records the copy of `src` published as `dest`, for the history and the summary.
    pub(super) fn record_copy(
        operation: &Mutex<FileOperation>,
        (src, dest): (&Path, &Path),
        output: &CopiedFile,
        transferred: Transferred,
    ) {
        use crate::models::transaction::{HistoryFileIdentity, HistoryMoveIdentity};
        let copied_identity = HistoryFileIdentity::from_file(&output.file)
            .map_err(|error| {
                log::warn!(
                    target: FILE_OPS_LOG_TARGET,
                    "Copy identity unavailable for {}: {error}",
                    dest.display()
                )
            })
            .ok();
        let Transferred {
            is_move,
            replaces,
            deferred,
        } = transferred;
        let moved_identity = if is_move {
            HistoryMoveIdentity::from_file(&output.file)
                .map_err(|error| {
                    log::warn!(
                        target: FILE_OPS_LOG_TARGET,
                        "Move identity unavailable for {}: {error}",
                        dest.display()
                    )
                })
                .ok()
        } else {
            None
        };
        let dest = dest.to_path_buf();
        let mut journal = operation.lock().unwrap();
        if replaces {
            journal.overwritten_files.push(dest.clone());
        } else {
            journal.created_files.push(dest.clone());
        }
        journal.copied_files.push((src.to_path_buf(), dest.clone()));
        journal.item_effect(src);
        if !is_move && !deferred {
            journal.item_done(src);
        }
        if let Some(identity) = moved_identity {
            journal.moved_file_identities.push((dest.clone(), identity));
        }
        match &output.content {
            CopiedContent::Hash(hash) => {
                journal
                    .copied_file_hashes
                    .push((dest.clone(), hash.clone()));
            }
            CopiedContent::Shared(content) => journal.shared_copies.push(SharedCopy {
                source: src.to_path_buf(),
                path: dest.clone(),
                content: *content,
            }),
        }
        if let Some(identity) = copied_identity {
            journal.copied_file_identities.push((dest, identity));
        }
    }

    /// Flushes the batch's copies, then verifies and removes each source in order. A source
    /// refused stays beside its copy: the user is asked about it once the others are gone.
    /// One whose copy is no longer there stays too.
    pub(super) fn finish_moves(
        batch: &mut MoveBatch,
        destination_tree: &DestinationTree,
        operation: &Mutex<FileOperation>,
        processed_files: &AtomicUsize,
        checkpoint: &dyn Fn() -> io::Result<()>,
        failures: &Failures,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        batch.bytes = 0;
        batch.started = None;
        if batch.moves.is_empty() {
            return Ok(());
        }
        {
            let _writing =
                crate::systems::copy_stages::enter(crate::systems::copy_stages::CopyStage::Writing);
            batch.flush(destination_tree).map_err(|error| {
                // Not removed: their copies may not be on the device.
                batch.moves.clear();
                format!("Cannot write the moved files to their device: {error}")
            })?;
        }
        let removed = |waiting: WaitingMove| {
            let mut journal = operation.lock().unwrap();
            journal.item_done(&waiting.source);
            journal
                .moved_files
                .push((waiting.source, waiting.destination));
            drop(journal);
            processed_files.fetch_add(1, Ordering::Relaxed);
        };
        let gone = |waiting: WaitingMove, error: io::Error| {
            let WaitingMove {
                source,
                destination,
                ..
            } = waiting;
            if !failures.asks() {
                return Err(format!("Cannot remove {source:?}: {error}"));
            }
            let folder = left_out::folder_in(destination_tree.path(), &destination);
            let mut journal = operation.lock().unwrap();
            journal.copy_gone(&source, &destination, folder);
            Ok(())
        };
        let copy_gone = |error: &io::Error| error.to_string() == MOVED_COPY_GONE;
        batch.remove_closed(failures, checkpoint);
        let mut refused = Vec::new();
        while let Some(mut waiting) = batch.moves.pop_front() {
            match waiting.finish(failures, checkpoint) {
                Ok(()) => removed(waiting),
                Err(error) if copy_gone(&error) => gone(waiting, error).inspect_err(|_| {
                    batch.moves.clear();
                })?,
                Err(error) => {
                    // The others would fail too: their sources stay.
                    if !failures.asks()
                        || stopped()
                        || super::super::failures::concerns_volume(&error)
                    {
                        batch.moves.clear();
                    }
                    refused.push((waiting, error));
                }
            }
        }
        for (mut waiting, mut error) in refused {
            loop {
                let WaitingMove {
                    source,
                    destination,
                    closed,
                    ..
                } = &waiting;
                let message = format!("Copied destination, but cannot remove {source:?}: {error}");
                let failure = Failure {
                    step: FailedStep::Removal,
                    source,
                    destination,
                    reading: true,
                    size: 0,
                    others: true,
                    refusal: Refusal::new(error, message),
                    change: closed.then_some(ProtectedChange::Remove { item: source }),
                };
                if failures.decide(failure, stopped)? == Next::LeftOut {
                    let there = waiting.output.at_its_destination().unwrap_or(true);
                    let mut journal = operation.lock().unwrap();
                    if there {
                        // Its copy is complete: transferring it again would not remove it.
                        journal.left_out.settled.push(waiting.source);
                    } else {
                        journal.forget_copy(&waiting.destination);
                    }
                    break;
                }
                match waiting.finish(failures, checkpoint) {
                    Ok(()) => {
                        removed(waiting);
                        break;
                    }
                    Err(again) if copy_gone(&again) => {
                        gone(waiting, again)?;
                        break;
                    }
                    Err(again) => error = again,
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/waiting_workers.rs"]
mod waiting_workers_tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "tests/replaced_moves.rs"]
mod tests;
