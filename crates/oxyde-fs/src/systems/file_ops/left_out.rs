//! A phone or a camera may fail to give a file, such as a video an iPhone does not manage to
//! convert: a transfer from it goes on with the others, then names those it left out.
use super::{FileOpType, FileOperation};
use crate::models::error::{FilesNotGiven, COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE};
use std::io::{self, ErrorKind};
use std::path::Path;

/// Names kept for the interface; the files beyond are counted.
const NAMED: usize = 200;

/// What the failure of one file means for a transfer from a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// The device did not give this file: the others may still come.
    Others,
    /// The device is gone.
    Gone,
    /// The destination is at fault, the copy differs, or the user stopped.
    Stop,
}

/// `answers` asks the device whether it is still there.
pub(super) fn after(error: &io::Error, answers: impl FnOnce() -> bool) -> After {
    let stops = matches!(
        error.kind(),
        ErrorKind::Interrupted
            | ErrorKind::PermissionDenied
            | ErrorKind::ReadOnlyFilesystem
            | ErrorKind::StorageFull
            | ErrorKind::QuotaExceeded
            | ErrorKind::FileTooLarge
            | ErrorKind::AlreadyExists
    );
    let message = error.to_string();
    let ours = [COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE];
    if stops || ours.iter().any(|cause| message.contains(cause)) {
        After::Stop
    } else if error.kind() == ErrorKind::NotConnected || !answers() {
        After::Gone
    } else {
        After::Others
    }
}

impl FileOperation {
    /// Goes on without `source`, planned for `size` bytes, that `cause` kept from being copied.
    pub(super) fn leave_out(&mut self, source: &Path, size: u64, cause: String) {
        log::warn!("Left on its device: {cause}");
        let selected = source
            .ancestors()
            .find(|path| self.item_progress.contains_key(*path))
            .map(Path::to_path_buf);
        if let Some(progress) = selected
            .as_ref()
            .and_then(|selected| self.item_progress.get_mut(selected))
        {
            progress.incomplete();
        }
        let reads = if self.op_type == FileOpType::Move {
            2
        } else {
            1
        };
        self.total_bytes = self.total_bytes.saturating_sub(size);
        self.verification_total = self.verification_total.saturating_sub(size * reads);
        let name = selected
            .as_ref()
            .and_then(|selected| source.strip_prefix(selected.parent()?).ok())
            .unwrap_or(source);
        let left = self.left_out.get_or_insert_with(|| FilesNotGiven {
            failed: 0,
            total: 0,
            names: Vec::new(),
            first: cause,
        });
        left.failed += 1;
        if left.names.len() < NAMED {
            left.names.push(name.to_string_lossy().into_owned());
        }
    }

    /// How a transfer that reached its end ends. A file transferred alone keeps its precise
    /// error.
    pub(super) fn without_left_out(&self) -> Result<(), String> {
        let Some(left) = &self.left_out else {
            return Ok(());
        };
        if self.total_files <= 1 {
            return Err(left.first.clone());
        }
        let left = FilesNotGiven {
            total: self.total_files,
            ..left.clone()
        };
        Err(left.to_string())
    }

    pub(super) fn left_out_files(&self) -> usize {
        self.left_out.as_ref().map_or(0, |left| left.failed)
    }
}

#[cfg(test)]
#[path = "tests/left_out.rs"]
mod tests;

/// Folders of this computer that a test takes for devices, with the files they fail to give.
#[cfg(test)]
pub(super) mod pretended {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    struct Pretended {
        root: PathBuf,
        refused: Vec<&'static str>,
        /// Whether it passes for a device.
        plugged: bool,
    }

    static DEVICES: Mutex<Vec<Pretended>> = Mutex::new(Vec::new());

    pub(in crate::systems::file_ops) fn plug(root: &Path, refused: &[&'static str]) {
        DEVICES.lock().unwrap().push(Pretended {
            root: root.to_path_buf(),
            refused: refused.to_vec(),
            plugged: true,
        });
    }

    /// From here on a folder of this computer, whose files still fail.
    pub(in crate::systems::file_ops) fn unplug(root: &Path) {
        for device in DEVICES.lock().unwrap().iter_mut() {
            device.plugged &= device.root != root;
        }
    }

    pub(in crate::systems::file_ops) fn root(path: &Path) -> Option<PathBuf> {
        let devices = DEVICES.lock().unwrap();
        let device = devices
            .iter()
            .find(|device| device.plugged && path.starts_with(&device.root))?;
        Some(device.root.clone())
    }

    /// What the system answers for a file its device did not give, once `read` partly.
    pub(in crate::systems::file_ops) fn read(path: &Path, bytes: u64) -> std::io::Result<()> {
        let devices = DEVICES.lock().unwrap();
        let refused = devices.iter().any(|device| {
            path.starts_with(&device.root) && device.refused.iter().any(|name| path.ends_with(name))
        });
        if refused && bytes > 0 {
            return Err(std::io::Error::other("Input/output error"));
        }
        Ok(())
    }
}
