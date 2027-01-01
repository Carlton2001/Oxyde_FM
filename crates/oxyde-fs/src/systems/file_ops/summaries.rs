//! Cheap display queries: never materialize per-file history for badges or polling.
use super::{CopyStage, FileOpType, FileOperation, FileOperationManager, OpStatus};

#[derive(Clone, Debug, PartialEq)]
pub struct OperationProgress {
    pub id: String,
    pub op_type: FileOpType,
    pub status: OpStatus,
    pub total_bytes: u64,
    pub processed_bytes: u64,
    pub total_files: usize,
    pub processed_files: usize,
    pub verification: Verification,
    /// It waits for the user to decide about an item that failed.
    pub asking: bool,
    /// Something meant for the Trash went for good instead, as the user agreed.
    pub deleted_for_good: bool,
    /// It has looked for all there is to do for a while: its share means nothing yet.
    pub preparing: bool,
}

/// Under this, a preparation is not told: its text would only flash.
const PREPARATION_TOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// How far a copy secured its data: the stage it is in past its bytes, and the
/// bytes read back out of those it will read back. `total` is zero for operations
/// that do not verify by bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Verification {
    pub stage: Option<CopyStage>,
    pub verified: u64,
    pub total: u64,
    /// False when what was written is read back alone: comparing a source on the network
    /// would download it twice.
    pub compared: bool,
}

impl Verification {
    /// The share read back, when the operation verifies by bytes.
    pub fn fraction(&self) -> Option<f64> {
        (self.total > 0).then(|| (self.verified.min(self.total)) as f64 / self.total as f64)
    }
}

impl FileOperation {
    fn verification(&self) -> Verification {
        Verification {
            stage: self.copy_stages.stage(),
            verified: self.copy_stages.verified().min(self.verification_total),
            total: self.verification_total,
            compared: self.copy_stages.compared(),
        }
    }

    /// The items found so far while it looks for all there is to do, before any total.
    fn found(&self) -> Option<usize> {
        let found = self.examined.load(std::sync::atomic::Ordering::Relaxed);
        let without_total = self.total_bytes == 0 && self.total_files == 0;
        let looking = match self.status {
            OpStatus::Calculating => without_total || found > 0,
            // Paused meanwhile, then resumed.
            OpStatus::Running | OpStatus::Paused => without_total && found > 0,
            _ => false,
        };
        looking.then_some(found)
    }

    fn progress(&self) -> OperationProgress {
        OperationProgress {
            id: self.id.clone(),
            op_type: self.op_type.clone(),
            status: self.status.clone(),
            total_bytes: self.total_bytes,
            processed_bytes: self.processed_bytes,
            total_files: self.total_files,
            processed_files: self.processed_files,
            verification: self.verification(),
            asking: self.questions.waiting(),
            deleted_for_good: self.deleted_for_good,
            preparing: self.found().is_some()
                && self
                    .active_duration()
                    .is_some_and(|active| active >= PREPARATION_TOLD),
        }
    }
}

/// One line of the operations list: what it does, to what, and how far it got.
#[derive(Clone, Debug, PartialEq)]
pub struct OperationSummary {
    pub progress: OperationProgress,
    /// The first source in name order and how many there are.
    pub first_source: Option<std::path::PathBuf>,
    pub source_count: usize,
}

/// The operation the operations window details: its progress and places, without
/// its sources or per-item results, which it reads apart and less often.
#[derive(Clone, Debug, PartialEq)]
pub struct OperationDetail {
    pub id: String,
    pub op_type: FileOpType,
    pub status: OpStatus,
    pub total_bytes: u64,
    pub processed_bytes: u64,
    pub total_files: usize,
    pub processed_files: usize,
    /// While it looks for all there is to do, the items found so far.
    pub found: Option<usize>,
    pub bytes_per_second: u64,
    pub speed_history: Vec<u64>,
    pub speed_samples: u64,
    pub duration_ms: Option<u64>,
    pub verification: Verification,
    /// It waits for the user to decide about an item that failed.
    pub asking: bool,
    pub turbo: bool,
    /// The first source in name order and how many there are.
    pub first_source: Option<std::path::PathBuf>,
    pub source_count: usize,
    pub source_parent: Option<std::path::PathBuf>,
    pub destination: Option<std::path::PathBuf>,
}

impl FileOperationManager {
    /// Every operation, oldest first, without cloning sources or per-item results.
    pub fn list_summaries(&self) -> Vec<OperationSummary> {
        let operations = self.operations.lock().unwrap();
        let mut summaries: Vec<_> = operations
            .values()
            .map(|operation| {
                let op = operation.lock().unwrap();
                (
                    op.sequence,
                    OperationSummary {
                        progress: op.progress(),
                        first_source: op.first_sources.first().cloned(),
                        source_count: op.sources.len(),
                    },
                )
            })
            .collect();
        summaries.sort_by_key(|(sequence, _)| *sequence);
        summaries.into_iter().map(|(_, summary)| summary).collect()
    }

    pub fn operation_detail(&self, id: &str) -> Option<OperationDetail> {
        let operations = self.operations.lock().unwrap();
        let op = operations.get(id)?.lock().unwrap();
        Some(OperationDetail {
            id: op.id.clone(),
            op_type: op.op_type.clone(),
            status: op.status.clone(),
            total_bytes: op.total_bytes,
            processed_bytes: op.processed_bytes,
            total_files: op.total_files,
            processed_files: op.processed_files,
            found: op.found(),
            bytes_per_second: op.bytes_per_second,
            speed_history: op.speed_history.clone(),
            speed_samples: op.speed_samples,
            duration_ms: op.duration_ms,
            verification: op.verification(),
            asking: op.questions.waiting(),
            turbo: op.turbo,
            first_source: op.first_sources.first().cloned(),
            source_count: op.sources.len(),
            source_parent: op.source_parent.clone(),
            destination: op.destination.clone().filter(|_| !op.for_drag),
        })
    }

    pub fn operation_progress(&self, id: &str) -> Option<OperationProgress> {
        let operations = self.operations.lock().unwrap();
        let progress = operations.get(id)?.lock().unwrap().progress();
        Some(progress)
    }
    pub fn operation_counts(&self) -> (usize, usize) {
        let operations = self.operations.lock().unwrap();
        let active = operations
            .values()
            .filter(|operation| !Self::is_final(&operation.lock().unwrap().status))
            .count();
        (operations.len(), active)
    }

    pub fn list_active_progress(&self) -> Vec<OperationProgress> {
        let operations = self.operations.lock().unwrap();
        let mut progress: Vec<_> = operations
            .values()
            .filter_map(|operation| {
                let op = operation.lock().unwrap();
                if Self::is_final(&op.status) {
                    return None;
                }
                Some((op.sequence, op.progress()))
            })
            .collect();
        progress.sort_by_key(|(sequence, _)| *sequence);
        progress.into_iter().map(|(_, summary)| summary).collect()
    }

    pub fn operation_state(&self, id: &str) -> Option<(FileOpType, OpStatus)> {
        self.operations.lock().unwrap().get(id).map(|operation| {
            let op = operation.lock().unwrap();
            (op.op_type.clone(), op.status.clone())
        })
    }
}

#[cfg(test)]
#[path = "tests/summaries.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/progress_poll.rs"]
mod progress_poll_tests;
