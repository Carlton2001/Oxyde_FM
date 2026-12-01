//! Cheap display queries: never materialize per-file history for badges or polling.
use super::{FileOpType, FileOperationManager, OpStatus};

#[derive(Clone, Debug, PartialEq)]
pub struct OperationProgress {
    pub id: String,
    pub op_type: FileOpType,
    pub status: OpStatus,
    pub total_bytes: u64,
    pub processed_bytes: u64,
    pub total_files: usize,
    pub processed_files: usize,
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
    pub bytes_per_second: u64,
    pub speed_history: Vec<u64>,
    pub duration_ms: Option<u64>,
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
                        progress: OperationProgress {
                            id: op.id.clone(),
                            op_type: op.op_type.clone(),
                            status: op.status.clone(),
                            total_bytes: op.total_bytes,
                            processed_bytes: op.processed_bytes,
                            total_files: op.total_files,
                            processed_files: op.processed_files,
                        },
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
            bytes_per_second: op.bytes_per_second,
            speed_history: op.speed_history.clone(),
            duration_ms: op.duration_ms,
            turbo: op.turbo,
            first_source: op.first_sources.first().cloned(),
            source_count: op.sources.len(),
            source_parent: op.source_parent.clone(),
            destination: op.destination.clone(),
        })
    }

    pub fn operation_progress(&self, id: &str) -> Option<OperationProgress> {
        let operations = self.operations.lock().unwrap();
        let op = operations.get(id)?.lock().unwrap();
        Some(OperationProgress {
            id: op.id.clone(),
            op_type: op.op_type.clone(),
            status: op.status.clone(),
            total_bytes: op.total_bytes,
            processed_bytes: op.processed_bytes,
            total_files: op.total_files,
            processed_files: op.processed_files,
        })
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
                Some((
                    op.sequence,
                    OperationProgress {
                        id: op.id.clone(),
                        op_type: op.op_type.clone(),
                        status: op.status.clone(),
                        total_bytes: op.total_bytes,
                        processed_bytes: op.processed_bytes,
                        total_files: op.total_files,
                        processed_files: op.processed_files,
                    },
                ))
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
