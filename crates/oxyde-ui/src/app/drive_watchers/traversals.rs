//! What keeps a drive busy while it ends: size measurements, searches and watches being set
//! up. Releasing the drive stops the first two and waits for all of them.

use super::path_on_drive;
use crate::app::OxydeApp;
use gpui::Context;
use std::any::Any;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// How long a drive operation waits for them: a slow key takes seconds to answer a read
/// already asked for, and to watch each of its folders.
const LIMIT: Duration = Duration::from_secs(15);

/// Gone once what works on the drive has let go of it, its handles closed.
pub(super) type Busy = Weak<dyn Any + Send + Sync>;

/// Waits until all of `busy` is over. Blocking.
pub(super) fn wait_for_end(busy: &[Busy]) {
    let started = Instant::now();
    while busy.iter().any(|it| it.strong_count() > 0) && started.elapsed() < LIMIT {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The watches being set up, which can take long over the whole content of a folder and
/// cannot be cut short.
#[derive(Default)]
pub(crate) struct StartingWatchers(Vec<(String, Busy)>);

impl StartingWatchers {
    /// The watch of `path` is being set up until the value returned is dropped.
    pub(super) fn begin(&mut self, path: &str) -> Arc<dyn Any + Send + Sync> {
        self.0.retain(|(_, busy)| busy.strong_count() > 0);
        let token: Arc<dyn Any + Send + Sync> = Arc::new(String::new());
        self.0.push((path.to_owned(), Arc::downgrade(&token)));
        token
    }

    pub(super) fn on_drive(&self, root: &str) -> Vec<Busy> {
        self.0
            .iter()
            .filter(|(path, _)| path_on_drive(path, root))
            .map(|(_, busy)| busy.clone())
            .collect()
    }
}

impl OxydeApp {
    /// Stops the measurements and searches on the drive at `root`, whose open folders
    /// would keep it busy; the sizes button stays on. Returns what to wait for.
    pub(super) fn stop_traversals_on(&mut self, root: &str, cx: &mut Context<Self>) -> Vec<Busy> {
        let mut busy: Vec<Busy> = Vec::new();
        let (mut searches, mut duplicates) = (Vec::new(), Vec::new());
        for workspace in self.workspaces_mut() {
            workspace.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    if path_on_drive(&tab.path, root) {
                        if let Some(measurement) = &tab.folder_sizes.cancellation {
                            let measurement = Arc::downgrade(measurement);
                            busy.push(measurement);
                        }
                        tab.leave_folder_sizes();
                    }
                    if let Some(search) = tab
                        .quick_search
                        .as_ref()
                        .filter(|search| search.running && path_on_drive(&search.root, root))
                    {
                        let search = Arc::downgrade(&search.cancellation.0);
                        busy.push(search);
                        searches.push(tab.id.clone());
                    }
                    let searched = crate::app::duplicate_tab::parse_duplicates_path(&tab.path);
                    if searched.is_some_and(|(roots, _)| {
                        roots.iter().any(|folder| path_on_drive(folder, root))
                    }) {
                        if let Some(search) = tab.duplicates_running() {
                            busy.push(search);
                        }
                        duplicates.push(tab.id.clone());
                    }
                }
            });
        }
        for id in searches {
            self.stop_quick_search(&id, cx);
        }
        for id in duplicates {
            self.stop_duplicate_search(&id, cx);
        }
        busy
    }
}
