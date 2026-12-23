//! Paces content reads on each physical disk, for every search at once.
use crate::models::DriveInfo;
use crate::utils::hardware::{get_physical_disk_id, is_ssd};
use dashmap::DashMap;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Files read at once on one disk, all searches together, and content threads of one search.
pub(super) const MAX_READERS: usize = 8;

/// Longest wait before the cancellation is checked again.
pub(super) const CANCELLATION_CHECK: Duration = Duration::from_millis(10);

static DISKS: LazyLock<DashMap<u64, Arc<Turns>>> = LazyLock::new(DashMap::new);

/// One Office document at a time: each starts a confined worker, whose own admission counts
/// the wait against the time allowed for the document.
static OFFICE: Turns = Turns::new();

#[derive(Default)]
struct Readers {
    count: usize,
    alone: bool,
}

/// Readers alternate between one alone and a bounded number together.
pub(super) struct Turns {
    readers: Mutex<Readers>,
    released: Condvar,
}

/// Held while reading; the next reader starts when it drops.
pub(super) struct Turn<'a>(&'a Turns);

impl Turns {
    pub(super) const fn new() -> Self {
        Self {
            readers: Mutex::new(Readers {
                count: 0,
                alone: false,
            }),
            released: Condvar::new(),
        }
    }

    fn readers(&self) -> MutexGuard<'_, Readers> {
        self.readers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a turn, `None` once cancelled.
    pub(super) fn take(&self, alone: bool, cancelled: &dyn Fn() -> bool) -> Option<Turn<'_>> {
        let mut readers = self.readers();
        loop {
            if cancelled() {
                return None;
            }
            let free = if alone {
                readers.count == 0
            } else {
                !readers.alone && readers.count < MAX_READERS
            };
            if free {
                readers.count += 1;
                readers.alone = alone;
                return Some(Turn(self));
            }
            readers = self
                .released
                .wait_timeout(readers, CANCELLATION_CHECK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut readers = self.0.readers();
        readers.count -= 1;
        readers.alone = false;
        drop(readers);
        self.0.released.notify_all();
    }
}

pub(super) fn office_turn(cancelled: &dyn Fn() -> bool) -> Option<Turn<'static>> {
    OFFICE.take(true, cancelled)
}

/// What one search knows of the disks it reads.
pub(super) struct Disks {
    /// Mounted drives, listed only when a solid-state disk may take several readers.
    drives: LazyLock<Vec<DriveInfo>>,
    several: Mutex<HashMap<u64, bool>>,
    /// The last folder asked for and its disk. Files come folder by folder: without it,
    /// every thread would query the system for the same new folder at the same time.
    folder: Mutex<Option<(PathBuf, u64)>>,
}

impl Disks {
    pub(super) fn new() -> Self {
        Self {
            drives: LazyLock::new(|| crate::platform::platform().volumes().roots()),
            several: Mutex::default(),
            folder: Mutex::default(),
        }
    }

    /// Several files at once only on an internal solid-state disk: a hard disk, a network
    /// share, a removable drive or an unknown medium reads one file at a time.
    pub(super) fn reads_several(&self, path: &Path) -> bool {
        self.several(get_physical_disk_id(path), path)
    }

    /// Held during the query, so that the threads waiting for the same folder share it.
    fn disk_of_file(&self, path: &Path) -> u64 {
        let mut last = self.folder.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((folder, disk)) = &*last {
            if path.parent() == Some(folder) {
                return *disk;
            }
        }
        let disk = get_physical_disk_id(path);
        *last = path.parent().map(|folder| (folder.to_path_buf(), disk));
        disk
    }

    fn several(&self, disk: u64, path: &Path) -> bool {
        let mut several = self.several.lock().unwrap_or_else(PoisonError::into_inner);
        *several
            .entry(disk)
            .or_insert_with(|| is_ssd(path) && on_fixed_drive(path, &self.drives))
    }

    /// Reads with the turn `path` needs on its disk; `None` once cancelled.
    pub(super) fn with_turn<T>(
        &self,
        path: &Path,
        cancelled: &dyn Fn() -> bool,
        read: impl FnOnce() -> T,
    ) -> Option<T> {
        let disk = self.disk_of_file(path);
        let turns = DISKS
            .entry(disk)
            .or_insert_with(|| Arc::new(Turns::new()))
            .clone();
        let _turn = turns.take(!self.several(disk, path), cancelled)?;
        Some(read())
    }
}

/// The deepest listed drive holding `path` decides; a path outside all of them is unknown.
fn on_fixed_drive(path: &Path, drives: &[DriveInfo]) -> bool {
    drives
        .iter()
        .filter(|drive| !drive.path.is_empty() && path.starts_with(&drive.path))
        .max_by_key(|drive| Path::new(&drive.path).components().count())
        .is_some_and(|drive| drive.drive_type == "fixed" && !drive.is_usb())
}

#[cfg(test)]
#[path = "tests/disk_turns.rs"]
mod tests;
