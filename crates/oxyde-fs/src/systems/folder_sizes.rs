use crate::models::{CommandError, FolderSizeResult};
use crate::platform::{follow_turbo_priority, MountPlace, RestoreNormalPriority, ThreadPriority};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, LazyLock,
};
use std::time::{Duration, Instant};
mod pools;

static SCAN_SLOTS: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(2)));
static SCAN_POOLS: LazyLock<Arc<pools::ScanPools>> =
    LazyLock::new(|| Arc::new(pools::ScanPools::new()));
static SCAN_TURBO: LazyLock<Arc<AtomicBool>> = LazyLock::new(|| Arc::new(AtomicBool::new(false)));

pub(crate) fn set_turbo(enabled: bool) {
    SCAN_TURBO.store(enabled, Ordering::Relaxed);
}

fn make_pool(threads: usize) -> Result<Arc<rayon::ThreadPool>, String> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|index| format!("oxyde-sizes-{index}"))
        .build()
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

#[derive(Clone)]
struct ScanCancellation {
    requested: Arc<AtomicBool>,
    abandoned: Arc<AtomicBool>,
}
impl ScanCancellation {
    fn cancelled(&self) -> bool {
        self.requested.load(Ordering::Relaxed) || self.abandoned.load(Ordering::Relaxed)
    }
    fn check(&self) -> Result<(), CommandError> {
        if self.cancelled() {
            Err(CommandError::Other(
                "Folder size calculation cancelled".into(),
            ))
        } else {
            Ok(())
        }
    }
}
struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn run_scan<T: Send + 'static>(
    requested: Arc<AtomicBool>,
    slots: Arc<tokio::sync::Semaphore>,
    job: impl FnOnce(ScanCancellation) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let abandoned = Arc::new(AtomicBool::new(false));
    let _cancel_on_drop = CancelOnDrop(abandoned.clone());
    let cancellation = ScanCancellation {
        requested,
        abandoned,
    };
    let mut acquire = Box::pin(slots.acquire_owned());
    let permit = loop {
        cancellation.check()?;
        match tokio::time::timeout(Duration::from_millis(25), &mut acquire).await {
            Ok(result) => {
                break result.map_err(|error| CommandError::SystemError(error.to_string()))?
            }
            Err(_) => continue,
        }
    };
    cancellation.check()?;
    tokio::task::spawn_blocking(move || {
        // Keep the slot until the physical worker finishes, even if its async
        // caller was dropped. Otherwise navigation could exceed the limit.
        let _permit = permit;
        cancellation.check()?;
        job(cancellation)
    })
    .await
    .map_err(|error| CommandError::SystemError(format!("Task join error: {error}")))?
}

/// Measures `path`, or gives up with `None` once the walk has lasted `limit`.
pub(crate) async fn calculate(
    path: PathBuf,
    limit: Option<Duration>,
    cancellation: Arc<AtomicBool>,
) -> Result<Option<FolderSizeResult>, CommandError> {
    run_scan(cancellation, SCAN_SLOTS.clone(), move |cancellation| {
        cancellation.check()?;
        if !path.is_dir() {
            return Err(CommandError::PathError("Path is not a directory".into()));
        }
        // Rayon workers take what comes from outside their pool last. A second
        // walk on the same pool would wait for nearly the entire first directory,
        // even though it already holds its own semaphore permit.
        let lane = SCAN_POOLS.acquire().map_err(CommandError::SystemError)?;
        let pool = lane
            .pool(
                crate::utils::hardware::is_ssd(&path),
                SCAN_TURBO.load(Ordering::Relaxed),
            )
            .map_err(CommandError::SystemError)?;
        scan(&path, limit, cancellation, pool, SCAN_TURBO.clone(), || {})
    })
    .await
}

fn scan(
    path: &Path,
    limit: Option<Duration>,
    cancellation: ScanCancellation,
    pool: Arc<rayon::ThreadPool>,
    turbo: Arc<AtomicBool>,
    checkpoint: impl Fn() + Sync,
) -> Result<Option<FolderSizeResult>, CommandError> {
    cancellation.check()?;
    let _restore_pool = RestorePoolPriority(pool.clone());
    let walk = Walk {
        cancellation,
        deadline: limit.map(|limit| Instant::now() + limit),
        late: AtomicBool::new(false),
        turbo,
        root_place: crate::platform::platform().mount_place(path),
        checkpoint,
        size: AtomicU64::new(0),
        folders: AtomicU64::new(0),
        files: AtomicU64::new(0),
    };
    // A root that is itself a link is not entered either.
    if !excluded(path) && std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        pool.scope(|scope| walk.visit(path, scope));
    }
    walk.cancellation.check()?;
    if walk.late.into_inner() {
        return Ok(None);
    }
    Ok(Some(FolderSizeResult {
        size: walk.size.into_inner(),
        folders_count: walk.folders.into_inner(),
        files_count: walk.files.into_inner(),
    }))
}

/// What the folders of one walk share.
struct Walk<C> {
    cancellation: ScanCancellation,
    deadline: Option<Instant>,
    /// The deadline passed before the end: the totals are partial.
    late: AtomicBool,
    turbo: Arc<AtomicBool>,
    root_place: Option<MountPlace>,
    /// Called for each entry read, before looking at the cancellation: for the tests.
    checkpoint: C,
    size: AtomicU64,
    folders: AtomicU64,
    files: AtomicU64,
}

impl<C: Fn() + Sync> Walk<C> {
    /// Adds up one folder from a single listing: on Windows it carries each size, where
    /// asking for them by path opens each file.
    ///
    /// Each subfolder is a task of its own, so that a deep tree costs no stack. A worker
    /// takes its newest one first: only the siblings along its branch wait in memory.
    fn visit<'walk>(&'walk self, folder: &Path, scope: &rayon::Scope<'walk>) {
        self.follow_turbo();
        if self.stopped() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        let (mut size, mut folders, mut files) = (0u64, 0u64, 0u64);
        for entry in entries.flatten() {
            (self.checkpoint)();
            self.follow_turbo();
            if self.stopped() {
                return;
            }
            // A link or a junction is neither a file nor a folder here.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() {
                files += 1;
                if let Ok(metadata) = entry.metadata() {
                    size = size.saturating_add(metadata.len());
                }
            } else if kind.is_dir() {
                let path = entry.path();
                if path.file_name().is_some_and(may_exclude) && excluded(&path) {
                    continue;
                }
                folders += 1;
                if !self.mounted_inside(&path) {
                    scope.spawn(move |scope| self.visit(&path, scope));
                }
            }
        }
        self.files.fetch_add(files, Ordering::Relaxed);
        self.folders.fetch_add(folders, Ordering::Relaxed);
        let _ = self
            .size
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                Some(value.saturating_add(size))
            });
    }

    fn stopped(&self) -> bool {
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.late.store(true, Ordering::Relaxed);
            return true;
        }
        self.cancellation.cancelled()
    }

    fn follow_turbo(&self) {
        follow_turbo_priority(self.turbo.load(Ordering::Relaxed), ThreadPriority::Normal);
    }

    /// Like Nautilus, a folder mounted inside (another file system, a bind mount) is
    /// counted but not entered.
    fn mounted_inside(&self, folder: &Path) -> bool {
        self.root_place.is_some_and(|root| {
            crate::platform::platform()
                .mount_place(folder)
                .is_some_and(|place| !root.holds(place))
        })
    }
}

struct RestorePoolPriority(Arc<rayon::ThreadPool>);
impl Drop for RestorePoolPriority {
    fn drop(&mut self) {
        self.0.broadcast(|_| drop(RestoreNormalPriority));
    }
}

const EXCLUDED_NAME: &str = "system volume information";
const EXCLUDED_BRANCH: [&str; 3] = ["microsoft", "windows", "containers"];

/// Match whole components so similarly named user folders remain measurable.
pub(crate) fn excluded(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let parts: Vec<_> = normalized.split('/').collect();
    parts.contains(&EXCLUDED_NAME) || parts.windows(3).any(|parts| parts == EXCLUDED_BRANCH)
}

/// Whether a folder called `name` can be `excluded` while its parent is not, told without
/// copying its path: it must end an excluded place. A Linux name may hold backslashes,
/// which `excluded` takes for separators.
fn may_exclude(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    name.eq_ignore_ascii_case(EXCLUDED_NAME.as_bytes())
        || name.eq_ignore_ascii_case(EXCLUDED_BRANCH[2].as_bytes())
        || name.contains(&b'\\')
}

#[cfg(test)]
#[path = "folder_sizes/tests/turbo.rs"]
mod turbo_tests;

#[cfg(test)]
#[path = "folder_sizes/tests/walk.rs"]
mod walk_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "folder_sizes/tests/mounts.rs"]
mod mount_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> FolderSizeResult {
        FolderSizeResult {
            size: 0,
            files_count: 0,
            folders_count: 0,
        }
    }

    #[test]
    fn queued_scan_can_be_cancelled_before_starting_its_worker() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let slots = Arc::new(tokio::sync::Semaphore::new(1));
            let _occupied = slots.clone().acquire_owned().await.unwrap();
            let requested = Arc::new(AtomicBool::new(false));
            let handle = tokio::spawn(run_scan(
                requested.clone(),
                slots,
                |_| -> Result<FolderSizeResult, _> { panic!("cancelled queued scan started") },
            ));
            tokio::time::sleep(Duration::from_millis(30)).await;
            requested.store(true, Ordering::Relaxed);
            assert!(tokio::time::timeout(Duration::from_secs(1), handle)
                .await
                .unwrap()
                .unwrap()
                .is_err());
        });
    }

    #[test]
    fn dropping_async_caller_cancels_worker_but_keeps_slot_until_it_finishes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let slots = Arc::new(tokio::sync::Semaphore::new(1));
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let (done_tx, done_rx) = tokio::sync::oneshot::channel();
            let handle = tokio::spawn(run_scan(
                Arc::new(AtomicBool::new(false)),
                slots.clone(),
                move |cancellation| {
                    ready_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    done_tx.send(cancellation.cancelled()).unwrap();
                    Ok(empty())
                },
            ));
            ready_rx.await.unwrap();
            handle.abort();
            assert!(handle.await.unwrap_err().is_cancelled());
            assert_eq!(slots.available_permits(), 0);
            release_tx.send(()).unwrap();
            assert!(done_rx.await.unwrap());
            let _permit = tokio::time::timeout(Duration::from_secs(1), slots.acquire())
                .await
                .unwrap()
                .unwrap();
        });
    }

    #[test]
    fn cancellation_during_traversal_never_returns_partial_totals() {
        let root = tempfile::tempdir().unwrap();
        for index in 0..64 {
            let folder = root.path().join(index.to_string());
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("file"), b"size").unwrap();
        }
        let requested = Arc::new(AtomicBool::new(false));
        let cancellation = ScanCancellation {
            requested: requested.clone(),
            abandoned: Arc::new(AtomicBool::new(false)),
        };
        let result = scan(
            root.path(),
            None,
            cancellation,
            make_pool(2).unwrap(),
            Arc::new(AtomicBool::new(false)),
            || requested.store(true, Ordering::Relaxed),
        );
        assert!(result.unwrap_err().to_string().contains("cancelled"));
    }

    #[test]
    #[ignore = "manual filesystem profile comparing per-folder pools with bounded independent scans"]
    fn profile_many_folder_scans() {
        let root = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..4)
            .map(|index| root.path().join(index.to_string()))
            .collect();
        for path in &paths {
            for branch in 0..32 {
                let folder = path.join(branch.to_string());
                std::fs::create_dir_all(&folder).unwrap();
                for file in 0..16 {
                    std::fs::write(folder.join(file.to_string()), b"generated fixture").unwrap();
                }
            }
        }
        let cancel = || ScanCancellation {
            requested: Arc::new(AtomicBool::new(false)),
            abandoned: Arc::new(AtomicBool::new(false)),
        };
        let start = std::time::Instant::now();
        let old: Vec<_> = paths
            .iter()
            .cloned()
            .map(|path| {
                std::thread::spawn(move || {
                    scan(
                        &path,
                        None,
                        cancel(),
                        make_pool(16).unwrap(),
                        Arc::new(AtomicBool::new(true)),
                        || {},
                    )
                    .unwrap()
                    .unwrap()
                })
            })
            .collect();
        for worker in old {
            assert_eq!(worker.join().unwrap().files_count, 512);
        }
        let previous = start.elapsed();
        let pools = Arc::new(pools::ScanPools::new());
        let slots = Arc::new(tokio::sync::Semaphore::new(2));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let start = std::time::Instant::now();
        runtime.block_on(async {
            let results = futures::future::join_all(paths.into_iter().map(|path| {
                let pools = pools.clone();
                run_scan(
                    Arc::new(AtomicBool::new(false)),
                    slots.clone(),
                    move |cancel| {
                        let lane = pools.acquire().unwrap();
                        scan(
                            &path,
                            None,
                            cancel,
                            lane.pool(true, true).unwrap(),
                            Arc::new(AtomicBool::new(true)),
                            || {},
                        )
                    },
                )
            }))
            .await;
            for result in results {
                assert_eq!(result.unwrap().unwrap().files_count, 512);
            }
        });
        eprintln!("4 folders x 512 files: per-folder pools (64 Rayon threads) {previous:?}; independent cached lanes (up to 16 threads, 2 active scans) {:?}", start.elapsed());
    }
}
