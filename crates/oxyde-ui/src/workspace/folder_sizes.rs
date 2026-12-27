//! Per-location work queue. Keep completed measurements of busy folders visible
//! while coalescing their refreshes behind folders without a first measurement.
use super::TabState;
use oxyde_platform_api::models::{FileEntry, FolderSizeResult};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const SIZE_FLASH_DURATION: Duration = Duration::from_millis(300);
const RESCAN_INTERVAL: Duration = Duration::from_secs(5);
/// What a first measurement may take before it lets the smaller folders go first.
const SHORT_LIMIT: Duration = Duration::from_millis(25);

pub(crate) fn measurable(file: &FileEntry) -> bool {
    file.is_dir && !file.is_symlink && !file.is_junction
}

/// Whether `path` can be a folder whose subfolders are measured on demand: not what a
/// search found, the trash nor the network.
pub(crate) fn measurable_place(path: &str) -> bool {
    !path.contains("://") && !path.starts_with("::{") && path != "__network_vincinity__"
}

fn path_key(path: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        path.replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        path.to_owned()
    }
}

#[derive(Clone, Default)]
pub(crate) struct FolderSizes {
    pub(crate) generation: u64,
    pub(crate) cancellation: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) publication: Option<Arc<gpui::Task<()>>>,
    revision: u64,
    // Render/layout snapshots clone TabState on the UI thread. Keep their
    // copies cheap, just like the file list, even with many queued folders.
    queue: Arc<VecDeque<String>>,
    /// Folders too large for a short first measurement, started again after the others.
    postponed: Arc<VecDeque<String>>,
    pending: Arc<HashMap<String, Pending>>,
    running: Arc<HashMap<String, Running>>,
    ready: Arc<HashMap<String, (u64, FolderSizeResult)>>,
    last_completed: Arc<HashMap<String, Instant>>,
    provisional: Arc<HashSet<String>>,
    flashes: Arc<HashMap<String, Instant>>,
}

#[derive(Clone)]
struct Running {
    revision: u64,
    removed: bool,
    /// Gives way after `SHORT_LIMIT`.
    short: bool,
}

#[derive(Clone)]
struct Pending {
    revision: u64,
    not_before: Instant,
    forced: bool,
}

/// Who may take a free slot.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Folders without a size yet, not tried.
    First,
    /// Those that lasted.
    Postponed,
    /// Folders to measure again.
    Repeat,
}

impl FolderSizes {
    pub(crate) fn flash_updated_size(&mut self, path: String) {
        let now = Instant::now();
        let flashes = Arc::make_mut(&mut self.flashes);
        flashes.retain(|_, started| now.duration_since(*started) < SIZE_FLASH_DURATION);
        flashes.insert(path, now);
    }

    pub(crate) fn size_flashes(&self) -> Arc<HashMap<String, Instant>> {
        self.flashes.clone()
    }

    pub(crate) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn enqueue(&mut self, path: String) {
        self.enqueue_at(path, Instant::now());
    }

    fn enqueue_at(&mut self, path: String, now: Instant) {
        self.revision = self.revision.wrapping_add(1);
        // Watcher activity dirties the measurement, not its publication identity.
        // In particular, a first completed traversal must always be publishable.
        let measured = self.running.contains_key(&path)
            || self.ready.contains_key(&path)
            || self.last_completed.contains_key(&path);
        if measured {
            Arc::make_mut(&mut self.provisional).insert(path.clone());
        }
        let minimum = self
            .last_completed
            .get(&path)
            .map_or(now, |completed| *completed + RESCAN_INTERVAL);
        // Repeated events defer automatic refreshes until the folder is quiet.
        // A manual request remains eligible despite subsequent watcher events.
        let forced = self.pending.get(&path).filter(|job| job.forced);
        let not_before = forced.map_or_else(
            || minimum.max(if measured { now + RESCAN_INTERVAL } else { now }),
            |job| job.not_before,
        );
        let forced = forced.is_some();
        if Arc::make_mut(&mut self.pending)
            .insert(
                path.clone(),
                Pending {
                    revision: self.revision,
                    not_before,
                    forced,
                },
            )
            .is_none()
        {
            Arc::make_mut(&mut self.queue).push_back(path);
        }
    }

    fn force_at(&mut self, path: String, now: Instant) {
        self.enqueue_at(path.clone(), now);
        let job = Arc::make_mut(&mut self.pending).get_mut(&path).unwrap();
        job.not_before = now;
        job.forced = true;
    }

    #[cfg(test)]
    fn take_batch(&mut self) -> Vec<(String, u64)> {
        self.take_available(2)
    }

    pub(crate) fn take_available(&mut self, capacity: usize) -> Vec<(String, u64)> {
        self.take_available_at(capacity, Instant::now())
    }

    fn take_available_at(&mut self, capacity: usize, now: Instant) -> Vec<(String, u64)> {
        let capacity = capacity.min(2usize.saturating_sub(self.running.len()));
        let mut batch = Vec::new();
        while batch.len() < capacity {
            // One large folder advances beside the short measurements: a list of large
            // folders would otherwise stay empty until each had been tried.
            let large_running = self.running.values().any(|job| !job.short);
            let large = if large_running {
                None
            } else {
                self.next_due(Line::Postponed, now)
            };
            // Never spend an available slot on a repeat scan while a first scan is
            // eligible. FIFO order is preserved within each class.
            let next = large
                .map(|path| (path, false))
                .or_else(|| Some((self.next_due(Line::First, now)?, true)))
                .or_else(|| Some((self.next_due(Line::Postponed, now)?, false)))
                .or_else(|| Some((self.next_due(Line::Repeat, now)?, false)));
            let Some((path, short)) = next else {
                break;
            };
            let Some(job) = Arc::make_mut(&mut self.pending).remove(&path) else {
                continue;
            };
            Arc::make_mut(&mut self.running).insert(
                path.clone(),
                Running {
                    revision: job.revision,
                    removed: false,
                    short,
                },
            );
            batch.push((path, job.revision));
        }
        batch
    }

    /// Takes the next folder of `line` that may start; the others keep their order.
    fn next_due(&mut self, line: Line, now: Instant) -> Option<String> {
        let queue = Arc::make_mut(match line {
            Line::Postponed => &mut self.postponed,
            Line::First | Line::Repeat => &mut self.queue,
        });
        for _ in 0..queue.len() {
            let path = queue.pop_front()?;
            let waits = self.running.contains_key(&path)
                || self.ready.contains_key(&path)
                || (line == Line::First && self.last_completed.contains_key(&path))
                || self
                    .pending
                    .get(&path)
                    .is_some_and(|job| job.not_before > now);
            if !waits {
                return Some(path);
            }
            queue.push_back(path);
        }
        None
    }

    /// How long the measurement of `path` just taken may last.
    pub(crate) fn limit(&self, path: &str) -> Option<Duration> {
        self.running
            .get(path)
            .is_some_and(|job| job.short)
            .then_some(SHORT_LIMIT)
    }

    /// The short measurement of `path` was not enough: it starts again, without a limit,
    /// once the smaller folders have their size.
    pub(crate) fn postpone(&mut self, path: &str, revision: u64) {
        let wanted = self.current(self.generation, path, revision);
        self.finish(path, revision);
        if !wanted {
            return;
        }
        // A change seen meanwhile asked for a second pass, which this one replaces.
        Arc::make_mut(&mut self.queue).retain(|queued| queued != path);
        Arc::make_mut(&mut self.provisional).remove(path);
        let forced = self.pending.get(path).is_some_and(|job| job.forced);
        self.revision = self.revision.wrapping_add(1);
        Arc::make_mut(&mut self.pending).insert(
            path.to_owned(),
            Pending {
                revision: self.revision,
                not_before: Instant::now(),
                forced,
            },
        );
        Arc::make_mut(&mut self.postponed).push_back(path.to_owned());
    }

    /// Whether a folder shown has been measured since the sizes were asked for.
    pub(crate) fn has_measured(&self) -> bool {
        !self.last_completed.is_empty()
    }

    pub(crate) fn current(&self, generation: u64, path: &str, revision: u64) -> bool {
        self.generation == generation
            && self
                .running
                .get(path)
                .is_some_and(|job| job.revision == revision && !job.removed)
    }

    pub(crate) fn finish(&mut self, path: &str, revision: u64) {
        if self
            .running
            .get(path)
            .is_some_and(|job| job.revision == revision)
        {
            Arc::make_mut(&mut self.running).remove(path);
        }
    }

    /// Release the physical slot before any list preparation or publication.
    pub(crate) fn complete(&mut self, path: String, revision: u64, size: FolderSizeResult) {
        self.complete_at(path, revision, size, Instant::now());
    }

    fn complete_at(&mut self, path: String, revision: u64, size: FolderSizeResult, now: Instant) {
        if self.current(self.generation, &path, revision) {
            Arc::make_mut(&mut self.ready).insert(path.clone(), (revision, size));
            Arc::make_mut(&mut self.last_completed).insert(path.clone(), now);
            if let Some(job) = Arc::make_mut(&mut self.pending).get_mut(&path) {
                if !job.forced {
                    job.not_before = job.not_before.max(now + RESCAN_INTERVAL);
                }
            }
        }
        self.finish(&path, revision);
    }

    pub(crate) fn has_ready(&self) -> bool {
        !self.ready.is_empty()
    }

    pub(crate) fn provisional_paths(&self) -> Arc<HashSet<String>> {
        self.provisional.clone()
    }

    pub(crate) fn ready_batch(&self) -> Vec<(String, u64, FolderSizeResult)> {
        self.ready
            .iter()
            .take(128)
            .map(|(path, (revision, size))| (path.clone(), *revision, size.clone()))
            .collect()
    }

    pub(crate) fn publication_current(&self, generation: u64, path: &str, revision: u64) -> bool {
        self.generation == generation
            && self
                .ready
                .get(path)
                .is_some_and(|(current, _)| *current == revision)
    }

    pub(crate) fn published(&mut self, paths: &[(String, u64)]) {
        let ready = Arc::make_mut(&mut self.ready);
        for (path, revision) in paths {
            if ready
                .get(path)
                .is_some_and(|(current, _)| current == revision)
            {
                ready.remove(path);
                if !self.pending.contains_key(path) && !self.running.contains_key(path) {
                    Arc::make_mut(&mut self.provisional).remove(path);
                }
            }
        }
    }
}

impl TabState {
    /// Whether the tab lists a folder whose subfolders are measured on demand, which an
    /// archive's are not either.
    pub(crate) fn measures_folders(&self) -> bool {
        measurable_place(&self.path) && self.archive_root.is_none()
    }

    /// Whether the sizes are asked for and shown here. The button stays on, hidden, in the
    /// places crossed that measure nothing.
    pub(crate) fn shows_folder_sizes(&self) -> bool {
        self.show_size_histogram && self.measures_folders()
    }

    /// The measurements shown for `paths` that no change has put in doubt since.
    pub(crate) fn settled_folder_sizes(
        &self,
        paths: &[String],
    ) -> HashMap<String, FolderSizeResult> {
        if !self.shows_folder_sizes() {
            return HashMap::new();
        }
        let paths: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let sizes = &self.folder_sizes;
        self.files
            .iter()
            .filter(|file| {
                paths.contains(file.path.as_str())
                    && measurable(file)
                    && file.is_calculated
                    && !sizes.pending.contains_key(&file.path)
                    && !sizes.running.contains_key(&file.path)
                    && !sizes.provisional.contains(&file.path)
            })
            .filter_map(|file| {
                let size = FolderSizeResult {
                    size: file.size,
                    files_count: file.files_count?,
                    folders_count: file.folders_count?,
                };
                Some((file.path.clone(), size))
            })
            .collect()
    }

    pub(crate) fn refresh_folder_sizes(&mut self) {
        if !self.shows_folder_sizes() {
            return;
        }
        let now = Instant::now();
        for file in self.files.iter().filter(|file| measurable(file)) {
            let active = self
                .folder_sizes
                .running
                .get(&file.path)
                .is_some_and(|job| !job.removed)
                || self.folder_sizes.ready.contains_key(&file.path);
            if self.folder_sizes.pending.contains_key(&file.path)
                || (!active
                    && (!file.is_calculated || self.folder_sizes.provisional.contains(&file.path)))
            {
                self.folder_sizes.force_at(file.path.clone(), now);
            }
        }
    }

    /// A replacement watcher may leave a gap for measurements already started.
    /// Untouched initial requests will be read after installation and need no
    /// synthetic invalidation or second pass.
    pub(crate) fn reconcile_folder_size_watcher(&mut self) {
        if !self.shows_folder_sizes() {
            return;
        }
        for file in self.files.iter().filter(|file| measurable(file)) {
            if file.is_calculated
                || self.folder_sizes.running.contains_key(&file.path)
                || self.folder_sizes.ready.contains_key(&file.path)
                || self.folder_sizes.last_completed.contains_key(&file.path)
            {
                self.folder_sizes.enqueue(file.path.clone());
            }
        }
    }

    /// Turns the sizes off.
    pub(crate) fn reset_folder_sizes(&mut self) {
        self.leave_folder_sizes();
        self.show_size_histogram = false;
        self.sizes_paused = false;
    }

    /// Stops the measurements of the folder left and forgets them, the button staying as
    /// it is for the next folder.
    pub(crate) fn leave_folder_sizes(&mut self) {
        if let Some(cancellation) = &self.folder_sizes.cancellation {
            cancellation.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.size_calculation = None;
        self.folder_sizes = FolderSizes {
            generation: self.folder_sizes.generation.wrapping_add(1),
            ..Default::default()
        };
    }

    /// None invalidates all directories; Some targets only immediate children.
    pub(crate) fn invalidate_folder_sizes(
        &mut self,
        paths: Option<&std::collections::HashSet<String>>,
    ) {
        if !self.shows_folder_sizes() {
            return;
        }
        let paths = paths.map(|paths| {
            paths
                .iter()
                .map(|path| path_key(path))
                .collect::<std::collections::HashSet<_>>()
        });
        for file in self.files.iter().filter(|file| measurable(file)) {
            if paths
                .as_ref()
                .is_none_or(|paths| paths.contains(&path_key(&file.path)))
            {
                self.folder_sizes.enqueue(file.path.clone());
            }
        }
    }

    pub(crate) fn queue_missing_folder_sizes(&mut self) {
        if !self.shows_folder_sizes() {
            return;
        }
        let eligible: std::collections::HashSet<_> = self
            .files
            .iter()
            .filter(|file| measurable(file))
            .map(|file| file.path.clone())
            .collect();
        Arc::make_mut(&mut self.folder_sizes.pending).retain(|path, _| eligible.contains(path));
        Arc::make_mut(&mut self.folder_sizes.queue).retain(|path| eligible.contains(path));
        Arc::make_mut(&mut self.folder_sizes.postponed).retain(|path| eligible.contains(path));
        Arc::make_mut(&mut self.folder_sizes.ready).retain(|path, _| eligible.contains(path));
        Arc::make_mut(&mut self.folder_sizes.last_completed)
            .retain(|path, _| eligible.contains(path));
        Arc::make_mut(&mut self.folder_sizes.provisional).retain(|path| eligible.contains(path));
        // Keep a removed scan's slot occupied until its physical request ends.
        // A recreated path queues a new scan but cannot overlap the old one.
        for (path, job) in Arc::make_mut(&mut self.folder_sizes.running) {
            if !eligible.contains(path) {
                job.removed = true;
            }
        }
        for file in self
            .files
            .iter()
            .filter(|file| measurable(file) && !file.is_calculated)
        {
            if !self.folder_sizes.pending.contains_key(&file.path)
                && !self.folder_sizes.ready.contains_key(&file.path)
                && self
                    .folder_sizes
                    .running
                    .get(&file.path)
                    .is_none_or(|job| job.removed)
            {
                self.folder_sizes.enqueue(file.path.clone());
            }
        }
    }
}

#[cfg(test)]
#[path = "folder_sizes/tests/queue.rs"]
mod tests;

#[cfg(test)]
#[path = "folder_sizes/tests/live.rs"]
mod live_tests;

#[cfg(test)]
#[path = "folder_sizes/tests/large.rs"]
mod large_tests;
