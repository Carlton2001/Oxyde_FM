//! When a new copy's data must reach the device. A file copied on its own is flushed
//! before it is kept. A batch flushes each volume it wrote once instead, like `cp`
//! followed by `sync`: per-file flushes cost several times the copy of small files
//! on Btrfs and NTFS. A move still removes no source before its copy is flushed.
//!
//! Linux leaves the files to the page cache until `syncfs`, which also waits for what every
//! other program is writing to the volume: a few files are flushed one by one instead, with
//! the folders that name them, where the file system allows it. Windows writes each file
//! and its metadata to the device at once, and shares only the flush of the device's
//! own cache, asked through the last file written: that flush covers the whole device.
use crate::platform::platform;
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};

thread_local! {
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
    static LEFT: Cell<bool> = const { Cell::new(false) };
}

/// Copies on this thread may leave their flush to the caller until dropped.
pub struct Deferral(bool);

/// Called only for a new file: a replacement is flushed before its rename over
/// the file it replaces.
pub fn defer() -> Deferral {
    LEFT.set(false);
    Deferral(DEFERRED.replace(true))
}

impl Deferral {
    /// Whether the copy did leave its flush: the caller then owes one to its volume.
    pub fn left(&self) -> bool {
        LEFT.get()
    }
}

impl Drop for Deferral {
    fn drop(&mut self) {
        DEFERRED.set(self.0);
        LEFT.set(false);
    }
}

/// Whether the copy running on this thread may leave its flush to the caller.
pub fn deferred() -> bool {
    DEFERRED.get()
}

/// The copy running on this thread leaves its flush to the caller.
pub fn leave() {
    LEFT.set(true);
}

/// Takes back a flush left to the caller, for the copy to do it after all.
pub fn take_back() -> bool {
    LEFT.replace(false)
}

/// Volumes written by deferred copies, each held through the last of its files.
#[derive(Default)]
pub struct Pending {
    volumes: Mutex<HashMap<u64, File>>,
    /// Whether files are kept to be flushed themselves, rather than their whole volume.
    few: bool,
    files: Mutex<Vec<File>>,
    since: Mutex<Option<Instant>>,
}

impl Pending {
    /// Longest wait of a Windows copy in the device's own cache. The last one also stays
    /// closed to other programs until then: its handle, kept for the flush, shares nothing.
    const AGE: Duration = Duration::from_millis(250);
    /// Files and folders worth flushing one by one: about 1 ms each on an idle SSD, where
    /// the volume takes 3 to 10 ms for any number.
    pub const FEW: usize = 32;

    /// For an operation that writes `items` files and folders in all.
    pub fn for_items(items: usize) -> Self {
        Self {
            few: items <= Self::FEW,
            ..Self::default()
        }
    }

    /// Another batch of the same operation.
    pub fn another(&self) -> Self {
        Self {
            few: self.few,
            ..Self::default()
        }
    }

    /// Remembers the volume holding `file`, a copy whose flush was deferred. Windows
    /// flushes through this handle, which must be the one that wrote the file.
    pub fn record(&self, file: &File) -> io::Result<()> {
        if self.few && platform().flushes_alone(file) {
            let file = file.try_clone()?;
            self.files
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(file);
            return Ok(());
        }
        self.record_volume(file)
    }

    /// Remembers the whole volume holding `file`.
    pub fn record_volume(&self, file: &File) -> io::Result<()> {
        let volume = volume(file)?;
        let file = file.try_clone()?;
        let previous = {
            let mut volumes = self.volumes.lock().unwrap_or_else(|e| e.into_inner());
            volumes.insert(volume, file)
        };
        // Closed out of the lock: an antivirus may scan the file then.
        drop(previous);
        self.since
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(Instant::now);
        Ok(())
    }

    /// Flushes the volumes once the oldest copy has waited long enough, so that a power
    /// cut during a long batch only reaches its last moments. Called while the batch
    /// runs, paused or not. Not on Linux, where a flush waits for every pending write of
    /// the volume, other programs' included.
    pub fn flush_aged(&self) -> io::Result<()> {
        let aged = cfg!(target_os = "windows")
            && self
                .since
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some_and(|since| since.elapsed() >= Self::AGE);
        if aged {
            self.flush()?;
        }
        Ok(())
    }

    /// Flushes every copy recorded since the last call, for a caller that holds no folder.
    pub fn flush(&self) -> io::Result<()> {
        self.flush_in(|_| Ok(()))
    }

    /// Flushes every copy recorded since the last call. `folders` gives each folder that
    /// may name one of them, asked only when they are flushed one by one.
    pub fn flush_in(
        &self,
        folders: impl FnOnce(&mut dyn FnMut(&File) -> io::Result<()>) -> io::Result<()>,
    ) -> io::Result<()> {
        let files = std::mem::take(&mut *self.files.lock().unwrap_or_else(|e| e.into_inner()));
        let mut result = Ok(());
        for file in &files {
            result = result.and(file.sync_all());
        }
        if let Some(last) = files.last() {
            // A folder held without the right to read it cannot be flushed.
            let mut whole = false;
            result = result.and(folders(&mut |folder| {
                if platform().flushes_alone(folder) {
                    return folder.sync_all();
                }
                whole = true;
                Ok(())
            }));
            if whole {
                result = result.and(platform().sync_volume(last));
            }
        }
        result.and(self.flush_volumes(|file| platform().sync_volume(file)))
    }

    fn flush_volumes(&self, sync: impl Fn(&File) -> io::Result<()>) -> io::Result<()> {
        // First: a copy recorded from here on starts a new wait.
        *self.since.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
fn volume(file: &File) -> io::Result<u64> {
    Ok(std::os::unix::fs::MetadataExt::dev(&file.metadata()?))
}

#[cfg(not(unix))]
fn volume(file: &File) -> io::Result<u64> {
    Ok(platform().file_identity(file)?.volume())
}

#[cfg(test)]
#[path = "copy_durability/tests/durability.rs"]
mod tests;
