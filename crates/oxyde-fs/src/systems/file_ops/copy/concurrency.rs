//! How many files a Turbo copy handles at once. Normal mode always copies one by one.
use crate::platform::platform;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

// Measurement hook only: zero keeps the production policy.
static BENCHMARK_WORKERS: AtomicUsize = AtomicUsize::new(0);

/// Forces the Turbo copy worker count while `run` executes. Benchmarks only.
#[doc(hidden)]
pub fn with_copy_workers_for_benchmark<R>(workers: usize, run: impl FnOnce() -> R) -> R {
    BENCHMARK_WORKERS.store(workers, Ordering::Relaxed);
    let result = run();
    BENCHMARK_WORKERS.store(0, Ordering::Relaxed);
    result
}

/// Storage of a copy, from the most to the least fit for several streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Storage {
    Solid,
    Network,
    /// Rotating, USB or unknown.
    Other,
}

/// The least fit storage among the folders and files of `paths`, each with the volume it is on,
/// if known.
pub(super) fn storage<'a>(paths: impl Iterator<Item = (Option<u64>, &'a Path)>) -> Storage {
    storage_told(paths, |path| {
        if platform().volumes().is_ssd(path) {
            Storage::Solid
        } else if platform().is_network_path(path)
            // The mark of a share mounted on Linux (NFS, SMB, SSHFS).
            || platform().volumes().physical_disk_id(path) & (1 << 63) != 0
        {
            Storage::Network
        } else {
            Storage::Other
        }
    })
}

fn storage_told<'a>(
    paths: impl Iterator<Item = (Option<u64>, &'a Path)>,
    mut tell: impl FnMut(&Path) -> Storage,
) -> Storage {
    // One query per volume, not per file nor folder: one mounted in `C:\mnt\hdd` is not drive C.
    // The drive too: a cloned disk keeps the number of the other.
    let mut volumes = HashMap::new();
    let mut worst = Storage::Solid;
    for (volume, path) in paths {
        let drive = (volume, path.components().next());
        worst = worst.max(*volumes.entry(drive).or_insert_with(|| tell(path)));
        if worst == Storage::Other {
            break;
        }
    }
    worst
}

/// Workers a copy of `file_count` files may use with Turbo.
pub(super) fn copy_workers(file_count: usize, total_bytes: u64, storage: Storage) -> usize {
    let cores = std::thread::available_parallelism().map_or(4, |cores| cores.get());
    match BENCHMARK_WORKERS.load(Ordering::Relaxed) {
        _ if file_count == 0 => 0,
        0 => worker_count(file_count, total_bytes, cores, storage),
        forced => forced.min(file_count),
    }
}

/// On solid-state storage, parallel streams also hide per-file latency (security scans
/// of each read-back); on a share, they hide round trips. On a rotating disk, a head
/// movement costs about as much as reading 1 MiB: only files smaller than that, which
/// each take one anyway, gain from being handled together.
fn worker_count(file_count: usize, total_bytes: u64, cores: usize, storage: Storage) -> usize {
    let average = total_bytes / file_count.max(1) as u64;
    let parallel = match storage {
        Storage::Solid => file_count >= 2,
        Storage::Network => file_count >= 8 && average < 32 << 20,
        Storage::Other => file_count >= 8 && average < 1 << 20,
    };
    if parallel {
        cores.clamp(2, 4)
    } else {
        1
    }
}

#[cfg(test)]
#[path = "tests/concurrency.rs"]
mod tests;
