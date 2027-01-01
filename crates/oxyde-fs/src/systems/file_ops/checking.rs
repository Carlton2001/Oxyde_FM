//! The look for the conflicts of a transfer about to be queued. In an archive, it may have to
//! decode it whole: it shows with the operations meanwhile, and is paused and stopped there.
use super::{
    archives, portable, FileOperation, FileOperationManager, OpStatus, OperationScheduler,
};
use crate::commands::ops::conflicts_for;
use crate::models::{CommandError, ConflictEntry};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Shown until the end of the look, whatever its end.
struct Shown {
    operations: Arc<Mutex<HashMap<String, Arc<Mutex<FileOperation>>>>>,
    scheduler: Arc<OperationScheduler>,
    id: String,
}

impl Drop for Shown {
    fn drop(&mut self) {
        let operations = self.operations.lock();
        let mut operations = operations.unwrap_or_else(|poisoned| poisoned.into_inner());
        operations.remove(&self.id);
        drop(operations);
        self.scheduler.changed.notify_waiters();
    }
}

/// Whether a transfer reads or writes an archive or a device, which name their files with text.
pub(crate) fn leaves_folders(sources: &[PathBuf], destination: Option<&Path>) -> bool {
    let archives = archives::archive_operations();
    destination.is_some_and(|folder| archives.virtual_destination(folder))
        || portable::reaches(sources, destination.unwrap_or(Path::new("")))
        || sources.iter().any(|source| archives.virtual_source(source))
}

impl FileOperationManager {
    /// The conflicts of `transfer`, of `paths` to `target`, before it is queued. None when the
    /// user stopped it.
    pub fn look_for_conflicts(
        &self,
        mut transfer: FileOperation,
        paths: Vec<String>,
        target: String,
    ) -> Result<Option<Vec<ConflictEntry>>, CommandError> {
        let archives = archives::archive_operations();
        let decodes = archives.virtual_destination(Path::new(&target))
            || paths
                .iter()
                .any(|path| archives.virtual_source(Path::new(path)));
        transfer.sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        transfer.status = OpStatus::Calculating;
        transfer.execution_started = true;
        transfer.checking = true;
        let (id, stopped) = (transfer.id.clone(), transfer.cancel_flag.clone());
        let transfer = Arc::new(Mutex::new(transfer));
        let shown = decodes.then(|| {
            let mut operations = self.operations.lock().unwrap();
            operations.insert(id.clone(), transfer.clone());
            Shown {
                operations: self.operations.clone(),
                scheduler: self.scheduler.clone(),
                id,
            }
        });
        let found = conflicts_for(&transfer, paths, target, true);
        drop(shown);
        if stopped.load(Ordering::Relaxed) {
            return Ok(None);
        }
        found.map(Some)
    }
}

impl FileOperation {
    /// Stands for this operation while its conflicts are looked for again: stopped, paused and
    /// asking as it does, with its own counts.
    pub(super) fn check(&self) -> Self {
        let mut check = Self::new(self.op_type.clone(), Vec::new(), None, None);
        check.requested_destination = self.requested_destination.clone();
        check.cancel_flag = self.cancel_flag.clone();
        check.pause_flag = self.pause_flag.clone();
        check.turbo_flag = self.turbo_flag.clone();
        check.questions = self.questions.clone();
        check
    }
}
