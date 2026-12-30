//! The questions of `failures` for what the archive side reads and writes by itself.
use super::failures::{Asked, Failure, Failures, Next, Refusal};
use super::questions::FailedStep;
use super::{left_out, FileOperation, FileOperationManager};
use crate::models::error::MOVED_COPY_GONE;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A member of an archive, or what was to become one, that failed.
pub struct FailedMember<'a> {
    pub step: FailedStep,
    pub source: &'a Path,
    pub destination: &'a Path,
    /// Only its source was concerned yet.
    pub reading: bool,
    /// Its planned size.
    pub size: u64,
    /// What of it was already counted as done.
    pub done: u64,
    /// Others can go on without it.
    pub others: bool,
}

/// Asks the user about the members that fail, one after the other.
#[derive(Clone)]
pub struct Asking(Failures);

impl Asking {
    /// None when nobody answers: a failure then stops the operation. `directory` holds `folder`,
    /// for the files its volume cannot hold.
    pub fn new(
        op: &Arc<Mutex<FileOperation>>,
        folder: &Path,
        directory: Option<&std::fs::File>,
    ) -> Option<Self> {
        let failures = Failures::new(op, folder, directory, Asked::Room);
        failures.asks().then_some(Self(failures))
    }

    /// What is left out is named from `root` instead of the folder: the archive it was to enter,
    /// or the place where the folder goes in the end.
    pub fn named_from(self, root: &Path) -> Self {
        Self(self.0.named_from(root))
    }

    /// Whether `error` waits for the user, who may already have chosen to skip all that fails.
    pub fn waits(&self, error: &io::Error) -> bool {
        self.0.will_wait(error)
    }

    /// Waits for the user, unless `stopped`: whether `failed` is tried again, or left out, which
    /// the operation then reports. An error, of the same kind as `error`, when the operation
    /// stops there.
    pub fn again(
        &self,
        failed: FailedMember<'_>,
        error: io::Error,
        stopped: &dyn Fn() -> bool,
    ) -> io::Result<bool> {
        let FailedMember {
            step,
            source,
            destination,
            reading,
            size,
            done,
            others,
        } = failed;
        // Only the rest of it needs room.
        let size = if self.0.lacks_room(&error, size) {
            size.saturating_sub(done)
        } else {
            size
        };
        let kind = error.kind();
        let message = match kind {
            io::ErrorKind::PermissionDenied => "error_access_denied".to_string(),
            _ => error.to_string(),
        };
        let failure = Failure {
            step,
            source,
            destination,
            reading,
            size,
            others,
            refusal: Refusal::new(error, message),
            change: None,
        };
        match self.0.decide(failure, stopped) {
            Ok(Next::Again) => Ok(true),
            Ok(Next::LeftOut) => {
                self.0.undone(done);
                Ok(false)
            }
            Err(message) => Err(io::Error::new(kind, message)),
        }
    }
}

impl FileOperationManager {
    /// Asks about `source`, copied to `destination` in `folder` and that a move cannot remove:
    /// whether to try again. It stays otherwise, and is left out when `there` tells that its
    /// copy is gone.
    pub fn source_stays(
        op: &Arc<Mutex<FileOperation>>,
        folder: &Path,
        (source, destination): (&Path, &Path),
        error: io::Error,
        there: &mut dyn FnMut() -> bool,
    ) -> io::Result<bool> {
        let Some(asking) = Asking::new(op, folder, None) else {
            return Err(error);
        };
        if error.to_string().contains(MOVED_COPY_GONE) {
            let within = left_out::folder_in(folder, destination);
            op.lock().unwrap().copy_gone(source, destination, within);
            return Ok(false);
        }
        let failed = FailedMember {
            step: FailedStep::Removal,
            source,
            destination,
            reading: true,
            size: 0,
            done: 0,
            others: true,
        };
        let again = asking.again(failed, error, &|| false)?;
        if !again && there() {
            // Its copy is complete: transferring it again would not remove it.
            let mut locked = op.lock().unwrap();
            locked.left_out.settled.push(source.to_path_buf());
        }
        Ok(again)
    }
}
