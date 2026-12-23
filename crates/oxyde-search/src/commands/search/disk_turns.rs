//! Paces content reads on each physical disk, for every search at once.
use crate::utils::hardware::{get_physical_disk_id, is_internal_ssd};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Disk {
    number: u64,
    /// Whether it takes several readers together.
    several: bool,
}

/// What one search knows of the disks it reads.
pub(super) struct Disks {
    /// The searched folder, and where it really is: the walk enters it through a link, the
    /// ones below are not followed.
    root: PathBuf,
    real_root: PathBuf,
    /// The number of the disk holding a path, 0 when unknown.
    number: fn(&Path) -> u64,
    internal: fn(&Path) -> bool,
    several: Mutex<HashMap<u64, bool>>,
    /// The last folder asked for and its disk. Files come folder by folder: without it,
    /// every thread would query the system for the same new folder at the same time.
    folder: Mutex<Option<(PathBuf, Disk)>>,
}

impl Disks {
    pub(super) fn new(root: &Path) -> Self {
        Self::with(root, get_physical_disk_id, is_internal_ssd)
    }

    pub(super) fn with(root: &Path, number: fn(&Path) -> u64, internal: fn(&Path) -> bool) -> Self {
        Self {
            root: root.to_path_buf(),
            real_root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            number,
            internal,
            several: Mutex::default(),
            folder: Mutex::default(),
        }
    }

    /// Several files at once only on an internal solid-state disk: a hard disk, a network
    /// share, a removable drive or an unknown medium reads one file at a time.
    pub(super) fn reads_several(&self) -> bool {
        self.disk_of_target(&self.real_root).several
    }

    /// The disk of a path without links, as `canonicalize` returns them.
    pub(super) fn disk_of_target(&self, target: &Path) -> Disk {
        let number = (self.number)(target);
        let mut several = self.several.lock().unwrap_or_else(PoisonError::into_inner);
        let several = *several
            .entry(number)
            // 0 stands for every unknown disk.
            .or_insert_with(|| number != 0 && (self.internal)(target));
        Disk { number, several }
    }

    /// The disk of a file of the walk that is not a link: the files of a folder share it.
    /// Held during the query, so that the threads waiting for the same folder share it.
    pub(super) fn disk_of_file(&self, path: &Path) -> Disk {
        let mut last = self.folder.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((folder, disk)) = &*last {
            if path.parent() == Some(folder) {
                return *disk;
            }
        }
        let real = path
            .strip_prefix(&self.root)
            .map(|below| self.real_root.join(below));
        let disk = self.disk_of_target(real.as_deref().unwrap_or(path));
        *last = path.parent().map(|folder| (folder.to_path_buf(), disk));
        disk
    }

    /// Reads with a turn of `disk`; `None` once cancelled.
    pub(super) fn with_turn<T>(
        &self,
        disk: Disk,
        cancelled: &dyn Fn() -> bool,
        read: impl FnOnce() -> T,
    ) -> Option<T> {
        let turns = DISKS
            .entry(disk.number)
            .or_insert_with(|| Arc::new(Turns::new()))
            .clone();
        let _turn = turns.take(!disk.several, cancelled)?;
        Some(read())
    }
}

#[cfg(test)]
#[path = "tests/disk_turns.rs"]
mod tests;
