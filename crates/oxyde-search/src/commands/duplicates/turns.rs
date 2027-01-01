//! Paces what a duplicate search reads on each disk.
use crate::utils::hardware::{get_physical_disk_id, is_ssd};
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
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

/// Runs `work` with threads of its own: those the other tabs share would wait for the disks
/// it reads.
pub(super) fn in_own_pool<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    match rayon::ThreadPoolBuilder::new().build() {
        Ok(pool) => pool.install(work),
        Err(error) => {
            log::warn!("Files are compared in the shared threads: {error}");
            work()
        }
    }
}

/// What `work` returns for each of `items`, in no order. Those of a disk that reads one file at
/// a time go to one thread, by path, as the files of a folder are often close on the disk; the
/// thread pool takes the others. So only the thread reading a disk waits for it. `turn` tells
/// the one `work` takes, if any, and `path` the file it reads.
pub(super) fn read_all<T: Send, R: Send>(
    items: impl IntoIterator<Item = T>,
    turn: impl Fn(&T) -> Option<&Turn>,
    path: impl Fn(&T) -> PathBuf + Sync,
    work: impl Fn(T) -> Option<R> + Sync,
) -> Vec<R> {
    let mut together = Vec::new();
    let mut disks: BTreeMap<usize, Vec<T>> = BTreeMap::new();
    for item in items {
        match turn(&item).and_then(|turn| turn.0.as_ref().map(Arc::as_ptr)) {
            Some(disk) => disks.entry(disk.addr()).or_default().push(item),
            None => together.push(item),
        }
    }
    let (path, work) = (&path, &work);
    thread::scope(|scope| {
        let readers: Vec<_> = disks
            .into_values()
            .map(|mut items| {
                scope.spawn(move || {
                    items.sort_by_cached_key(|item| path(item).into_os_string());
                    items.into_iter().filter_map(work).collect::<Vec<R>>()
                })
            })
            .collect();
        let mut results: Vec<R> = together.into_par_iter().filter_map(work).collect();
        for reader in readers {
            match reader.join() {
                Ok(mut read) => results.append(&mut read),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        results
    })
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
