//! A drive missing from a survey is gone only once it has stayed missing for a while:
//! a network drive or a key being enumerated again vanishes for a moment, and a single
//! notification brings several surveys within a second.
//!
//! A drive back within that time was usually unmounted and mounted again. The watches of
//! its folders stayed on the old mount, which reports nothing more, and the new one may
//! hold other contents: its folders are watched and listed again.

use super::path_on_drive;
use crate::app::OxydeApp;
use gpui::Context;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a drive may be missing before its tabs leave it. The surveys that follow a
/// notification come at 0.15, 0.5, 1.25 and 2.75 s: the one at 2.75 s settles it.
pub(super) const GRACE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct DriveAbsences {
    since: HashMap<String, Instant>,
}

impl DriveAbsences {
    /// Of the drives `missing` from the survey made at `now`, those still to be shown.
    /// A drive back in a survey starts again from zero.
    pub(super) fn still_shown<T>(
        &mut self,
        missing: Vec<T>,
        path: impl Fn(&T) -> &str,
        now: Instant,
    ) -> Vec<T> {
        let mut since = HashMap::with_capacity(missing.len());
        let mut shown = Vec::new();
        for drive in missing {
            let first = self.since.get(path(&drive)).copied().unwrap_or(now);
            since.insert(path(&drive).to_owned(), first);
            if now.saturating_duration_since(first) < GRACE {
                shown.push(drive);
            }
        }
        self.since = since;
        shown
    }

    /// The drives missing from the previous survey.
    pub(super) fn missing(&self) -> impl Iterator<Item = &str> {
        self.since.keys().map(String::as_str)
    }
}

impl OxydeApp {
    /// Drops the watches on the drives `back` after an absence, for `reconcile_watchers`
    /// to install them on the current mount, and lists their watched folders again.
    pub(in crate::app) fn renew_returned_drives(
        &mut self,
        back: &[String],
        cx: &mut Context<Self>,
    ) {
        if back.is_empty() {
            return;
        }
        self.recheck_subfolders_on(back);
        let on_back = |path: &str| back.iter().any(|root| path_on_drive(path, root));
        let mut renewed: Vec<String> = self
            ._path_watchers
            .keys()
            .filter(|path| on_back(path))
            .cloned()
            .collect();
        for path in &renewed {
            if let Some(watcher) = self._path_watchers.remove(path) {
                let path = path.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = watcher.release(&path);
                    })
                    .detach();
            }
        }
        // A watch being installed may have reached the old mount: its result is dropped.
        renewed.extend(
            self.pending_watchers
                .keys()
                .filter(|path| on_back(path))
                .cloned(),
        );
        self.pending_watchers.retain(|path, _| !on_back(path));
        // Nor could the folders of a locked drive be watched.
        renewed.extend(
            self.failed_watchers
                .keys()
                .filter(|path| on_back(path))
                .cloned(),
        );
        self.failed_watchers.retain(|path, _| !on_back(path));
        if let Ok(mut queue) = self.watcher_changes.lock() {
            for path in renewed {
                queue.entry(path).or_default().rescan();
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/absences.rs"]
mod tests;
