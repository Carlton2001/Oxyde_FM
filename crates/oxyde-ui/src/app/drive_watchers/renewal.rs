//! Watches made again: after a watched folder was removed or renamed, which leaves its
//! watch on what is no longer there, and after a drive operation released them. Their
//! folders are listed again once watched, for the changes made in between.

use super::{DirectoryChanges, DirectoryWatcher};
use crate::app::OxydeApp;
use gpui::Context;
use std::collections::HashMap;

impl OxydeApp {
    /// Takes every watch out for a drive operation.
    pub(in crate::app) fn take_all_watchers(&mut self) -> HashMap<String, DirectoryWatcher> {
        self.watchers_to_relist
            .extend(self.pending_watchers.drain().map(|(path, _)| path));
        let watchers = std::mem::take(&mut self._path_watchers);
        self.watchers_to_relist.extend(watchers.keys().cloned());
        watchers
    }

    /// Takes the watch of `path` out, if installed.
    pub(in crate::app) fn take_watcher(&mut self, path: &str) -> Option<DirectoryWatcher> {
        let watcher = self._path_watchers.remove(path)?;
        self.watchers_to_relist.insert(path.to_owned());
        Some(watcher)
    }

    /// Watches again the folders whose `changed` say they were removed or renamed.
    pub(super) fn renew_gone_watchers(
        &mut self,
        changed: &HashMap<String, DirectoryChanges>,
        cx: &mut Context<Self>,
    ) {
        let mut renewed = false;
        for (path, change) in changed {
            if !change.root_gone {
                continue;
            }
            let pending = self.pending_watchers.remove(path).is_some();
            let watcher = self.take_watcher(path);
            if !pending && watcher.is_none() {
                continue;
            }
            renewed = true;
            self.watchers_to_relist.insert(path.clone());
            self.gone_folders.insert(path.clone());
            if let Some(watcher) = watcher {
                let path = path.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = watcher.release(&path);
                    })
                    .detach();
            }
        }
        if renewed {
            self.reconcile_watchers(cx);
        }
    }

    /// The watch of `path` was just made or refused: lists the folder again if it changed
    /// hands meanwhile.
    pub(super) fn watch_renewed(&mut self, path: &str, installed: bool) {
        if installed {
            self.gone_folders.remove(path);
        }
        if self.watchers_to_relist.remove(path) {
            if let Ok(mut queue) = self.watcher_changes.lock() {
                queue.entry(path.to_owned()).or_default().rescan();
            }
        }
    }

    /// A folder gone then listed again is watched at once, not after `WATCHER_RETRY`.
    pub(in crate::app) fn retry_returned_folder(&mut self, path: &str) {
        if self.failed_watchers.contains_key(path) && self.gone_folders.remove(path) {
            self.failed_watchers.remove(path);
            self.watchers_to_relist.insert(path.to_owned());
        }
    }
}
