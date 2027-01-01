//! What the operations panel shows of an operation without walking its sources
//! while rendering: their shared folder, the first ones by name, and how long the
//! work ran without its pauses.
use super::FileOperation;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "tests/overview.rs"]
mod tests;

/// Sources a card lists before offering the full list.
pub(super) const PREVIEW_LEN: usize = 5;

/// The folder holding every source, or `None` when they come from several.
pub(super) fn common_parent(sources: &[PathBuf]) -> Option<PathBuf> {
    let parent = sources.first()?.parent()?;
    sources
        .iter()
        .all(|source| source.parent() == Some(parent))
        .then(|| parent.to_path_buf())
}

/// A path with the name it is sorted by.
struct Named<'a> {
    path: &'a Path,
    name: Cow<'a, str>,
    lowercase: String,
}

impl<'a> Named<'a> {
    fn new(path: &'a Path) -> Self {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        Self {
            path,
            lowercase: name.to_lowercase(),
            name,
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        crate::utils::compare_natural(&self.lowercase, &other.lowercase)
            .then_with(|| crate::utils::compare_natural(&self.name, &other.name))
            .then_with(|| self.path.cmp(other.path))
    }
}

/// Natural, case-insensitive name order, as the file list sorts by name.
pub fn compare_names(left: &Path, right: &Path) -> Ordering {
    Named::new(left).compare(&Named::new(right))
}

/// The first `count` sources in name order, in one pass over them.
pub(super) fn first_by_name(sources: &[PathBuf], count: usize) -> Vec<PathBuf> {
    let mut first: Vec<Named> = Vec::with_capacity(count + 1);
    for source in sources {
        let source = Named::new(source);
        let at = first.partition_point(|kept| kept.compare(&source).is_le());
        if at < count {
            first.insert(at, source);
            first.truncate(count);
        }
    }
    first.iter().map(|kept| kept.path.to_path_buf()).collect()
}

impl FileOperation {
    /// Starts or ends a pause of the running work. A pause before the work
    /// started costs nothing, as the clock starts with it.
    pub(super) fn pause_clock(&mut self, paused: bool) {
        let now = Instant::now();
        match (paused, self.paused_since) {
            (true, None) if self.started_at.is_some() => self.paused_since = Some(now),
            (false, Some(since)) => {
                self.paused_total += now.duration_since(since);
                self.paused_since = None;
                // The next speed sample measures work only.
                self.speed_sample_at = Some(now);
                self.speed_sample_bytes = self.processed_bytes;
            }
            _ => {}
        }
    }

    /// Excludes from the duration the wait for an answer asked at `since`, when the pauses
    /// lasted `paused`: from the last progress of the other workers, if they went on.
    pub(super) fn waited(&mut self, since: Instant, paused: Duration) {
        let idle = self.progressed_at.map_or(since, |last| last.max(since));
        let until = self.paused_since.unwrap_or_else(Instant::now);
        let counted = self.paused_total.saturating_sub(paused);
        self.paused_total += until
            .saturating_duration_since(idle)
            .saturating_sub(counted);
    }

    /// Time spent working since the start, pauses excluded.
    pub(super) fn active_duration(&self) -> Option<Duration> {
        let started = self.started_at?;
        let ongoing = self
            .paused_since
            .map_or(Duration::ZERO, |since| since.elapsed());
        Some(
            started
                .elapsed()
                .saturating_sub(self.paused_total + ongoing),
        )
    }
}
