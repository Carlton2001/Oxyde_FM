use super::drive_watchers::{drive_of, size_change_queued};
use super::{
    file_preparation::{self, Owner},
    OxydeApp,
};
use crate::paths::path_within;
use crate::workspace::{FileUpdate, TabState};
use futures::{stream::FuturesUnordered, FutureExt, StreamExt};
use gpui::*;
use oxyde_platform_api::models::{DriveInfo, FolderSizeResult};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct CancelSizeCalculation(Arc<AtomicBool>);
impl Drop for CancelSizeCalculation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn calculate(
    path: String,
    revision: u64,
    limit: Option<std::time::Duration>,
    cancellation: Arc<AtomicBool>,
) -> (
    String,
    u64,
    Result<Option<FolderSizeResult>, oxyde_core::models::CommandError>,
) {
    let result = oxyde_archive::commands::io::calculate_folder_size_within(
        path.clone(),
        limit,
        cancellation,
    )
    .await;
    (path, revision, result)
}

/// Moves the sizes button of `tab` from its folder to `path`, before the tab goes there.
/// Servers, removable drives and hard disks cost too much to be measured unasked: the
/// button is off there, unless it was pressed on them, and comes back on an internal SSD.
pub(super) fn follow_sizes(tab: &mut TabState, path: &str, drives: &[DriveInfo]) {
    let searched = super::search::parse_search_path(&tab.path).map(|(root, _)| root);
    let left = searched.as_deref().unwrap_or(&tab.path);
    // Nothing is measured there, and the tab may come back.
    if !crate::workspace::measurable_place(path) {
        if crate::workspace::measurable_place(left) {
            tab.sizes_left = Some(left.to_owned());
        }
        return;
    }
    let drive = drive_of(path, drives);
    // An internal disk of unknown kind, as on Linux at times, passes for an SSD.
    let cheap = drive.is_some_and(|drive| {
        let media = drive.media_type.as_deref().unwrap_or_default();
        drive.drive_type == "fixed"
            && !drive.is_usb()
            && !media.contains("HDD")
            && !crate::platform::platform().volumes().polls(drive)
    });
    let wanted = tab.show_size_histogram || tab.sizes_paused;
    if cheap {
        tab.show_size_histogram = wanted;
        tab.sizes_paused = false;
        return;
    }
    // Back from the Recycle Bin or the network, the folder left before is compared.
    let left = match tab.sizes_left.as_deref() {
        Some(before) if !crate::workspace::measurable_place(left) => before,
        _ => left,
    };
    let stays = match drive {
        Some(drive) => drive_of(left, drives).is_some_and(|other| other.path == drive.path),
        None => {
            let (left, path) = (std::path::Path::new(left), std::path::Path::new(path));
            path_within(path, left) || path_within(left, path)
        }
    };
    if !stays {
        tab.show_size_histogram = false;
        tab.sizes_paused = wanted;
    }
}

impl OxydeApp {
    pub(crate) fn calculate_sizes(&mut self, cx: &mut Context<Self>) {
        self.context_menus.clear();
        let Some(tab) = self.state.active_tab_mut() else {
            return;
        };
        if !tab.measures_folders() {
            cx.notify();
            return;
        }
        // A second press hides the sizes: cancel the scans and reload the plain listing.
        if tab.show_size_histogram {
            tab.reset_folder_sizes();
            let path = tab.path.clone();
            let pane_id = self.state.active_pane_id.clone();
            if let Some(index) = self
                .state
                .find_pane(&pane_id)
                .map(|pane| pane.active_tab_index)
            {
                self.refresh_tab_files(&pane_id, index, path, cx);
            }
            self.reconcile_watchers(cx);
            cx.notify();
            return;
        }
        tab.show_size_histogram = true;
        tab.sizes_paused = false;
        tab.queue_missing_folder_sizes();
        let id = tab.id.clone();
        // Install the recursive watcher before letting the first two scans run.
        // Otherwise its conservative gap check dirties those scans immediately.
        self.reconcile_watchers(cx);
        self.start_folder_sizes(&id, false, cx);
        cx.notify();
    }

    pub(super) fn schedule_folder_sizes(&mut self, id: &str, cx: &mut Context<Self>) {
        self.start_folder_sizes(id, true, cx);
    }

    pub(super) fn refresh_folder_size_requests(&mut self, id: &str, cx: &mut Context<Self>) {
        use super::drive_watchers::{take_size_changes, SizeChanges};
        let Some(tab) = self.tab_mut(id).filter(|tab| tab.shows_folder_sizes()) else {
            return;
        };
        let root = tab.path.clone();
        let reliable = self
            ._path_watchers
            .get(&root)
            .is_some_and(|watcher| watcher.reliable_size_events());
        // A click may precede the watcher's 500 ms delivery tick. Do not miss
        // those changes or deliver them twice after this manual refresh.
        let changes = take_size_changes(&self.watcher_changes, &root);
        let mut affected = Vec::new();
        self.for_each_main_window(cx, |this, _| {
            this.state.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    if tab.path != root || !tab.shows_folder_sizes() {
                        continue;
                    }
                    match &changes {
                        SizeChanges::None => continue,
                        SizeChanges::All => tab.invalidate_folder_sizes(None),
                        SizeChanges::Children(paths) => tab.invalidate_folder_sizes(Some(paths)),
                    }
                    affected.push(tab.id.clone());
                }
            });
        });
        if let Some(tab) = self.tab_mut(id) {
            // Without a healthy recursive native watcher, silence does not
            // establish freshness (notably between polling snapshots).
            if !reliable {
                tab.invalidate_folder_sizes(None);
            }
            tab.refresh_folder_sizes();
        }
        for other in affected.into_iter().filter(|other| other != id) {
            self.schedule_folder_sizes(&other, cx);
        }
    }

    /// The sizes of `paths` that the active tab shows and keeps up to date, which spare
    /// Properties another walk. Without a healthy recursive native watcher, nothing says
    /// that a size still holds.
    pub(super) fn known_folder_sizes(
        &mut self,
        paths: &[String],
    ) -> HashMap<String, FolderSizeResult> {
        let Some(tab) = self.state.active_tab_mut() else {
            return HashMap::new();
        };
        let watched = !self.pending_watchers.contains_key(&tab.path)
            && self
                ._path_watchers
                .get(&tab.path)
                .is_some_and(|watcher| watcher.reliable_size_events());
        if !watched {
            return HashMap::new();
        }
        let mut sizes = tab.settled_folder_sizes(paths);
        sizes.retain(|path, _| !size_change_queued(&self.watcher_changes, &tab.path, path));
        sizes
    }

    pub(super) fn resume_folder_sizes_after_watcher(
        &mut self,
        id: &str,
        installed: bool,
        cx: &mut Context<Self>,
    ) {
        if installed {
            if let Some(tab) = self.tab_mut(id) {
                tab.reconcile_folder_size_watcher();
            }
        }
        // A failed installation must not strand the initial calculation.
        self.start_folder_sizes(id, false, cx);
        cx.notify();
    }

    fn start_folder_sizes(&mut self, id: &str, debounce: bool, cx: &mut Context<Self>) {
        if self.pending_file_requests.contains_key(id) || self.ejecting_drive {
            return;
        }
        if !self.enter_window_of_tab(id) {
            return;
        }
        let Some(tab) = self.state.find_tab_mut(id) else {
            return;
        };
        if self.pending_watchers.contains_key(&tab.path) {
            return;
        }
        if !tab.shows_folder_sizes()
            || tab.size_calculation.is_some()
            || !tab.folder_sizes.has_pending()
            || !matches!(tab.load_status, crate::workspace::TabLoadStatus::Ready)
        {
            return;
        }
        // Entering a folder is no burst of changes.
        let debounce = debounce && tab.folder_sizes.has_measured();
        let id = id.to_owned();
        let root = tab.path.clone();
        let generation = tab.folder_sizes.generation;
        let cancellation = Arc::new(AtomicBool::new(false));
        tab.folder_sizes.cancellation = Some(cancellation.clone());
        let cancel_on_drop = CancelSizeCalculation(cancellation.clone());
        let task = cx.spawn(async move |this, cx| {
            let _cancel_on_drop = cancel_on_drop;
            let mut calculations = FuturesUnordered::new();
            // Explicit activation starts now. Watcher bursts still coalesce.
            if debounce {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            }
            loop {
                let capacity = 2 - calculations.len();
                let batch = this.update(cx, |app, cx| {
                    let loading = app.pending_file_requests.contains_key(&id) || app.ejecting_drive;
                    let tab = app.tab_mut(&id)?;
                    if tab.path != root || tab.folder_sizes.generation != generation { return None; }
                    let ready = matches!(tab.load_status, crate::workspace::TabLoadStatus::Ready);
                    let batch = if loading || !ready { Vec::new() } else { tab.folder_sizes.take_available(capacity) };
                    let batch: Vec<_> = batch
                        .into_iter()
                        .map(|(path, revision)| {
                            let limit = tab.folder_sizes.limit(&path);
                            (path, revision, limit)
                        })
                        .collect();
                    if batch.is_empty() && calculations.is_empty() && !tab.folder_sizes.has_pending() {
                        tab.size_calculation = None;
                        cx.notify();
                        None
                    } else { Some(batch) }
                }).ok().flatten();
                let Some(batch) = batch else { return; };
                for (path, revision, limit) in batch {
                    calculations.push(calculate(path, revision, limit, cancellation.clone()));
                }
                if calculations.is_empty() {
                    // A hot folder's follow-up can be delayed while all physical
                    // slots are free. Keep the task alive until it becomes due.
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    continue;
                }
                // Check for newly queued work while one slow scan occupies
                // only one slot. No second scan of the same folder may start.
                let next = futures::select_biased! {
                    result = calculations.next().fuse() => result,
                    _ = cx.background_executor().timer(std::time::Duration::from_millis(500)).fuse() => continue,
                };
                let Some((path, revision, result)) = next else { return; };
                let proceed = this.update(cx, |app, cx| {
                    let tab = app.tab_mut(&id)?;
                    if tab.path != root || tab.folder_sizes.generation != generation { return None; }
                    match result {
                        Ok(Some(size)) => tab.folder_sizes.complete(path, revision, size),
                        Ok(None) => tab.folder_sizes.postpone(&path, revision),
                        Err(error) => {
                            tab.folder_sizes.finish(&path, revision);
                            if !cancellation.load(Ordering::Relaxed) {
                                log::warn!("Cannot calculate size of {path}: {error}");
                            }
                        }
                    }
                    // Publishing has its own task: it never occupies a scan slot.
                    app.publish_folder_sizes(&id, cx);
                    Some(())
                }).ok().flatten();
                if proceed.is_none() { return; }
            }
        });
        tab.size_calculation = Some(Arc::new(task));
        cx.notify();
    }

    fn publish_folder_sizes(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        if tab.folder_sizes.publication.is_some() || !tab.folder_sizes.has_ready() {
            return;
        }
        let id = id.to_owned();
        let root = tab.path.clone();
        let generation = tab.folder_sizes.generation;
        let task = cx.spawn(async move |this, cx| {
            loop {
                // Coalesce up to 128 results before each publication batch.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
                let batch = this
                    .update(cx, |app, _| {
                        let tab = app.tab_mut(&id)?;
                        if tab.path != root || tab.folder_sizes.generation != generation {
                            return None;
                        }
                        let batch = tab.folder_sizes.ready_batch();
                        if batch.is_empty() {
                            tab.folder_sizes.publication = None;
                            None
                        } else {
                            Some(batch)
                        }
                    })
                    .ok()
                    .flatten();
                let Some(batch) = batch else {
                    return;
                };
                let directories = batch
                    .iter()
                    .map(|(path, revision, _)| (path.clone(), *revision))
                    .collect();
                let owner = Owner::FolderSizes {
                    id: id.clone(),
                    path: root.clone(),
                    generation,
                    directories,
                };
                let update = FileUpdate::FolderSizes(
                    batch
                        .into_iter()
                        .map(|(path, _, size)| (path, size))
                        .collect(),
                );
                let Some(handle) = this.upgrade() else {
                    return;
                };
                let applied = file_preparation::prepare(&handle, cx, &owner, update).await;
                let proceed = this
                    .update(cx, |app, cx| {
                        let tab = app.tab_mut(&id)?;
                        if tab.path != root || tab.folder_sizes.generation != generation {
                            return None;
                        }
                        if applied {
                            if let Owner::FolderSizes { directories, .. } = &owner {
                                tab.folder_sizes.published(directories);
                                cx.notify();
                            }
                        }
                        // Navigation/removal still reject obsolete measurements;
                        // ordinary changes leave the value visible as provisional.
                        Some(())
                    })
                    .ok()
                    .flatten();
                if proceed.is_none() {
                    return;
                }
            }
        });
        tab.folder_sizes.publication = Some(Arc::new(task));
    }
}

#[cfg(test)]
#[path = "sizes/tests/follow.rs"]
mod follow_tests;
