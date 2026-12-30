//! The questions about the items that fail on their way from or to a device. One that is gone
//! still stops the transfer: nothing else could follow.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::{is_portable, text, Devices, Run};
use crate::models::error::PORTABLE_DEVICE_GONE;
use std::io;
use std::path::Path;

/// An item that failed, from where and to where. `size` is what was planned of it.
pub(super) struct Stuck<'a> {
    pub(super) step: FailedStep,
    pub(super) source: &'a Path,
    pub(super) destination: &'a Path,
    pub(super) reading: bool,
    pub(super) size: u64,
}

impl Run {
    /// Whether the user has `stuck` tried again, or it is left out. `message` when the transfer
    /// stops there.
    pub(super) fn again(
        &self,
        failures: &Failures,
        devices: &mut Devices,
        stuck: Stuck<'_>,
        error: io::Error,
        message: String,
    ) -> Result<bool, String> {
        let Stuck {
            step,
            source,
            destination,
            reading,
            size,
        } = stuck;
        for path in [source, destination] {
            if failures.asks() && is_portable(path) {
                let answers = devices.entry(text(path));
                if answers.is_err_and(|error| error.kind() == io::ErrorKind::NotConnected) {
                    return Err(PORTABLE_DEVICE_GONE.into());
                }
            }
        }
        let failure = Failure {
            step,
            source,
            destination,
            reading,
            size,
            others: failures.several(),
            refusal: Refusal::new(error, message),
            change: None,
        };
        let next = failures.decide(failure, &|| false)?;
        if next == Next::LeftOut && step == FailedStep::Removal {
            // Its copy is complete: transferring it again would not remove it.
            let mut operation = self.op.lock().unwrap();
            operation.left_out.settled.push(source.to_path_buf());
        }
        Ok(next == Next::Again)
    }
}
