//! A removable volume formatted from Oxyde's Format window, run as an operation: its
//! progress and Cancel show with the copies', and copies to the drive wait for it.
use super::{FileOpType, FileOperation, FileOperationManager, OpStatus};
use crate::commands::volume_format::{FormatProgress, FormatRequest, FormatStage};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

impl FileOperation {
    /// Formats the volume at `request.root`, which is the operation's only source: the
    /// scheduler keeps other operations on the drive waiting while it runs.
    pub fn format_volume(request: FormatRequest) -> Self {
        let root = PathBuf::from(&request.root);
        let mut operation = Self::new(FileOpType::Format, vec![root], None, None);
        operation.total_bytes = request.volume_bytes;
        operation.total_files = 1;
        operation.volume_format = Some(Arc::new(request));
        operation
    }

    /// The format this operation runs, if it is one.
    pub fn format_request(&self) -> Option<&FormatRequest> {
        self.volume_format.as_deref()
    }
}

/// Shows the format's share done as the share of the volume written. A capacity check
/// takes the bar's start: most of it before a quick format, little before a full one.
struct Progress<'a> {
    op: &'a Arc<Mutex<FileOperation>>,
    volume_bytes: u64,
    verify_bytes: u64,
}

impl Progress<'_> {
    fn share(from: u64, to: u64, done: u64, total: u64) -> u64 {
        if total == 0 {
            return to;
        }
        from + (u128::from(to - from) * u128::from(done.min(total)) / u128::from(total)) as u64
    }
}

impl FormatProgress for Progress<'_> {
    fn report(&self, stage: FormatStage, done: u64, total: u64) {
        let written = match stage {
            FormatStage::Preparing => 0,
            FormatStage::Verifying => Self::share(0, self.verify_bytes, done, total),
            FormatStage::Formatting => {
                Self::share(self.verify_bytes, self.volume_bytes, done, total)
            }
            FormatStage::Finishing => self.volume_bytes,
        };
        let delta = {
            let mut locked = self.op.lock().unwrap();
            if matches!(stage, FormatStage::Verifying | FormatStage::Formatting)
                && locked.status == OpStatus::Calculating
            {
                locked.status = OpStatus::Running;
            }
            written.saturating_sub(locked.processed_bytes)
        };
        if delta > 0 {
            FileOperationManager::archive_progress(self.op, delta);
        }
    }

    fn cancelled(&self) -> bool {
        self.op.lock().unwrap().cancel_flag.load(Ordering::Relaxed)
    }
}

impl FileOperationManager {
    pub(super) fn perform_format(op: &Arc<Mutex<FileOperation>>) -> Result<(), String> {
        let request = op
            .lock()
            .unwrap()
            .volume_format
            .clone()
            .ok_or("Missing format request")?;
        let verify_bytes = match (request.verify, request.quick) {
            (false, _) => 0,
            (true, true) => request.volume_bytes / 20 * 19,
            (true, false) => request.volume_bytes / 20,
        };
        let progress = Progress {
            op,
            volume_bytes: request.volume_bytes,
            verify_bytes,
        };
        crate::platform::platform()
            .volumes()
            .format_volume(&request, &progress)
            .map_err(|failure| failure.to_string())?;
        let mut locked = op.lock().unwrap();
        locked.processed_bytes = locked.total_bytes;
        locked.processed_files = 1;
        Ok(())
    }
}
