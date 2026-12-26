//! A phone or a camera may fail to give a file, such as a video an iPhone does not manage to
//! convert: a transfer from it goes on with the others, then names those it left out.
use super::{FileOpType, FileOperation};
use crate::models::error::{FilesNotGiven, COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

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

/// The folder of the phone or camera holding `path`, there as long as the device is.
pub(super) fn device_root(path: &Path) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = pretended::root(path) {
        return Some(root);
    }
    crate::platform::platform().device_root(path)
}

/// What a transfer went on without.
#[derive(Clone, Debug, Default)]
pub(super) struct LeftOut {
    /// Each file, with the folder it goes in, from the destination.
    pub(super) files: Vec<(PathBuf, PathBuf)>,
    /// Why the first is missing.
    first: String,
}

impl FileOperation {
    /// Goes on without `source`, planned for `size` bytes, that `cause` kept from being copied
    /// into `folder` of the destination.
    pub(super) fn leave_out(&mut self, source: &Path, folder: &Path, size: u64, cause: String) {
        log::warn!("Left on its device: {cause}");
        let selected = source
            .ancestors()
            .find(|path| self.item_progress.contains_key(*path))
            .map(Path::to_path_buf);
        if let Some(progress) = selected.and_then(|path| self.item_progress.get_mut(&path)) {
            progress.incomplete();
        }
        let reads = if self.op_type == FileOpType::Move {
            2
        } else {
            1
        };
        self.total_bytes = self.total_bytes.saturating_sub(size);
        self.verification_total = self.verification_total.saturating_sub(size * reads);
        if self.left_out.files.is_empty() {
            self.left_out.first = cause;
        }
        self.left_out
            .files
            .push((source.to_path_buf(), folder.to_path_buf()));
    }

    /// How a transfer that reached its end ends. A file transferred alone keeps its precise
    /// error.
    pub(super) fn without_left_out(&self) -> Result<(), String> {
        let LeftOut { files, first } = &self.left_out;
        if files.is_empty() {
            return Ok(());
        }
        if self.total_files <= 1 {
            return Err(first.clone());
        }
        let name = |(source, folder): &(PathBuf, PathBuf)| {
            let name = folder.join(source.file_name().unwrap_or_default());
            name.to_string_lossy().into_owned()
        };
        let left = FilesNotGiven {
            failed: files.len(),
            total: self.total_files,
            names: files.iter().take(NAMED).map(name).collect(),
            first: first.clone(),
        };
        Err(left.to_string())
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

    /// Plugged in again, `root` refuses only what is given now.
    pub(in crate::systems::file_ops) fn plug(root: &Path, refused: &[&'static str]) {
        let mut devices = DEVICES.lock().unwrap();
        devices.retain(|device| device.root != root);
        devices.push(Pretended {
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
