//! One staged copy per worker executable, kept until Oxyde exits. Writing and hashing a
//! copy, then the antivirus reading it at its first launch, took most of a worker's
//! start: later workers of the same executable start from the copy already checked.
//! Workers can only read and run it, and Oxyde holds it without write or delete sharing.
use super::{file_id, Runtime};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::Duration;

/// What the executable was when copied: an update makes a new copy.
#[derive(PartialEq, Eq)]
struct Stamp {
    /// None on FAT and exFAT, as on a USB stick: the length and date then decide.
    id: Option<(u64, [u8; 16])>,
    length: u64,
    modified: u64,
}
impl Stamp {
    fn read(source: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .access_mode(0x80) // FILE_READ_ATTRIBUTES
            .share_mode(7)
            .open(source)?;
        let metadata = file.metadata()?;
        Ok(Self {
            id: file_id(&file).ok(),
            length: metadata.file_size(),
            modified: metadata.last_write_time(),
        })
    }
}

type Slot = Arc<Mutex<Option<(Stamp, Arc<Runtime>)>>>;
static SLOTS: Mutex<Option<HashMap<PathBuf, Slot>>> = Mutex::new(None);

/// The copy of `source`, staged now if there is none or if `source` changed since.
pub(super) fn runtime(
    source: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Arc<Runtime>> {
    let source = crate::app_paths::real_path(source);
    let slot = SLOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_default()
        .entry(source.clone())
        .or_default()
        .clone();
    // Another worker of the same executable may be staging it: its copy serves this one.
    let mut staged = loop {
        checkpoint()?;
        match slot.try_lock() {
            Ok(staged) => break staged,
            Err(TryLockError::Poisoned(staged)) => break staged.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    // Read before copying: an executable replaced meanwhile no longer matches next time.
    let stamp = Stamp::read(&source)?;
    if let Some((current, runtime)) = staged.as_ref() {
        if *current == stamp {
            return Ok(runtime.clone());
        }
    }
    *staged = None;
    let runtime = Arc::new(Runtime::create(&source, checkpoint)?);
    *staged = Some((stamp, runtime.clone()));
    Ok(runtime)
}

/// Deletes the copies no worker uses, once the sessions have ended.
pub(in crate::platform) fn release() {
    SLOTS.lock().unwrap_or_else(PoisonError::into_inner).take();
}

/// As `release`, for the executables of a test's `folder`: their copies keep it from being
/// removed.
#[cfg(any(test, feature = "test-support"))]
pub(in crate::platform) fn release_from(folder: &Path) {
    let folder = crate::app_paths::real_path(folder);
    let mut slots = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(slots) = slots.as_mut() {
        slots.retain(|source, _| !source.starts_with(&folder));
    }
}

#[cfg(test)]
#[path = "tests/shared.rs"]
mod tests;
