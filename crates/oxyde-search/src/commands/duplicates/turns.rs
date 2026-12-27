//! Paces what a duplicate search reads on each disk.
use crate::utils::hardware::{get_physical_disk_id, is_ssd};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

/// How the files of a volume are read: one at a time on a disk that pays for seeks, all its
/// volumes together. A solid-state disk reads several at once, bounded by the thread pool.
#[derive(Clone, Debug, Default)]
pub(super) struct Turn(Option<Arc<Mutex<()>>>);

impl Turn {
    /// `read` must not wait for other files: it holds the disk.
    pub(super) fn read<T>(&self, read: impl FnOnce() -> T) -> T {
        let _alone = self
            .0
            .as_ref()
            .map(|disk| disk.lock().unwrap_or_else(PoisonError::into_inner));
        read()
    }
}

/// The disks a search reads.
pub(super) struct Turns {
    ssd: fn(&Path) -> bool,
    /// The number of the disk holding a path, 0 for every unknown one.
    number: fn(&Path) -> u64,
    disks: Mutex<HashMap<u64, Turn>>,
}

impl Turns {
    pub(super) fn new() -> Self {
        Self::with(is_ssd, get_physical_disk_id)
    }

    pub(super) fn with(ssd: fn(&Path) -> bool, number: fn(&Path) -> u64) -> Self {
        Self {
            ssd,
            number,
            disks: Mutex::default(),
        }
    }

    /// Asks the system, which on Windows takes longer than reading a small file: call it once
    /// for a volume, not for each file.
    pub(super) fn of(&self, path: &Path) -> Turn {
        if (self.ssd)(path) {
            return Turn(None);
        }
        let number = (self.number)(path);
        let mut disks = self.disks.lock().unwrap_or_else(PoisonError::into_inner);
        disks
            .entry(number)
            .or_insert_with(|| Turn(Some(Arc::default())))
            .clone()
    }
}

#[cfg(test)]
#[path = "tests/turns.rs"]
mod tests;
