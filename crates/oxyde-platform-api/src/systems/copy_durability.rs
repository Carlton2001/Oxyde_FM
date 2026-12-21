//! When a new copy's data must reach the device. A file copied on its own is flushed
//! before it is kept. A batch flushes each volume it wrote once instead, like `cp`
//! followed by `sync`: per-file flushes cost several times the copy of small files
//! on Btrfs and NTFS. A move still removes no source before its copy is flushed.
use crate::platform::platform;
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::sync::Mutex;

thread_local! {
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
}

/// Copies on this thread leave their flush to the caller until dropped.
pub struct Deferral(bool);

/// Called only for a new file: a replacement is flushed before its rename over
/// the file it replaces.
pub fn defer() -> Deferral {
    Deferral(DEFERRED.with(|deferred| deferred.replace(true)))
}

impl Drop for Deferral {
    fn drop(&mut self) {
        DEFERRED.with(|deferred| deferred.set(self.0));
    }
}

/// Whether the copy running on this thread may skip its own flush.
/// Read by the Linux copy only.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn deferred() -> bool {
    DEFERRED.with(Cell::get)
}

/// Volumes written by deferred copies, each held through one of its files.
#[derive(Default)]
pub struct Pending {
    volumes: Mutex<HashMap<u64, File>>,
}

impl Pending {
    /// Remembers the volume holding `file`, a copy whose flush was deferred.
    pub fn record(&self, file: &File) -> io::Result<()> {
        let Some(volume) = volume(file)? else {
            return Ok(());
        };
        let mut volumes = self.volumes.lock().unwrap_or_else(|e| e.into_inner());
        if let std::collections::hash_map::Entry::Vacant(entry) = volumes.entry(volume) {
            entry.insert(file.try_clone()?);
        }
        Ok(())
    }

    /// Flushes every volume recorded since the last call.
    pub fn flush(&self) -> io::Result<()> {
        self.flush_with(|file| platform().sync_volume(file))
    }

    fn flush_with(&self, sync: impl Fn(&File) -> io::Result<()>) -> io::Result<()> {
        let volumes = std::mem::take(&mut *self.volumes.lock().unwrap_or_else(|e| e.into_inner()));
        let mut result = Ok(());
        for file in volumes.values() {
            if let Err(error) = sync(file) {
                result = result.and(Err(error));
            }
        }
        result
    }
}

#[cfg(unix)]
fn volume(file: &File) -> io::Result<Option<u64>> {
    Ok(Some(std::os::unix::fs::MetadataExt::dev(&file.metadata()?)))
}

/// Windows copies flush themselves and are never deferred.
#[cfg(not(unix))]
fn volume(_file: &File) -> io::Result<Option<u64>> {
    Ok(None)
}

#[cfg(test)]
#[path = "copy_durability/tests/durability.rs"]
mod tests;
