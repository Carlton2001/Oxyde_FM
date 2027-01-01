//! Reading the folders of the sidebar's tree. A folder that keeps changing is read again
//! one reading at a time, followed by one more for what changed meanwhile, keeping the
//! arrows of the subfolders no change names: each one is a folder to open.

use crate::app::drive_watchers::DirectoryChanges;
use crate::app::OxydeApp;
use crate::paths::paths_match;
use gpui::*;
use oxyde_platform_api::models::SidebarNode;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

/// Arrows are all read again once the last time is this old: a subfolder can gain its
/// first folder without any change that names it.
const ARROWS_KEPT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct SidebarReading {
    /// Folders changed while being read, with the subfolders named since; `None` when
    /// any may have changed.
    follow_ups: HashMap<String, Option<HashSet<String>>>,
    /// When every arrow of a folder was last read.
    complete: HashMap<String, Instant>,
}

impl SidebarReading {
    fn follow_up(&mut self, path: &str, named: Option<HashSet<String>>) {
        let entry = self
            .follow_ups
            .entry(path.to_owned())
            .or_insert_with(|| Some(HashSet::new()));
        match (entry.as_mut(), named) {
            (Some(entry), Some(named)) => entry.extend(named),
            _ => *entry = None,
        }
    }
}

/// The arrows of `nodes` still good after a change that named `named`.
fn known_arrows(nodes: &[SidebarNode], named: &HashSet<String>) -> HashMap<String, bool> {
    let named: HashSet<OsString> = named
        .iter()
        .filter_map(|path| Path::new(path).file_name().map(ToOwned::to_owned))
        .collect();
    nodes
        .iter()
        .filter(|node| {
            Path::new(&node.path)
                .file_name()
                .is_some_and(|name| !named.contains(name))
        })
        .map(|node| (node.path.clone(), node.has_subdirs))
        .collect()
}

impl OxydeApp {
    pub(crate) fn request_sidebar_nodes(
        &mut self,
        path: String,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let is_drive = self.places.drives.iter().any(|drive| drive.path == path);
        if self.ejecting_drive {
            return;
        }
        if (!self.state.expanded_paths.contains(&path) && !is_drive)
            || (!force && self.places.sidebar_nodes.contains_key(&path))
            || (!force && self.pending_sidebar_requests.contains_key(&path))
        {
            return;
        }
        self.read_sidebar_nodes(path, None, cx);
    }

    /// Reads again the folders of the tree that `changed` says changed.
    pub(in crate::app) fn reread_sidebar_nodes(
        &mut self,
        changed: &HashMap<String, DirectoryChanges>,
        cx: &mut Context<Self>,
    ) {
        for (path, change) in changed {
            if !change.is_listing() || !self.shows_in_tree(path) {
                continue;
            }
            self.reread_sidebar_folder(path.clone(), change.named_children(), cx);
        }
    }

    fn shows_in_tree(&self, path: &str) -> bool {
        self.workspaces()
            .any(|state| state.expanded_paths.contains(path))
            || self.places.drives.iter().any(|drive| drive.path == path)
    }

    fn reread_sidebar_folder(
        &mut self,
        path: String,
        named: Option<HashSet<String>>,
        cx: &mut Context<Self>,
    ) {
        // A new reading would make the pending one obsolete, and so on while changes
        // keep coming.
        if self.pending_sidebar_requests.contains_key(&path) {
            self.sidebar_reading.follow_up(&path, named);
        } else {
            self.read_sidebar_nodes(path, named, cx);
        }
    }

    fn read_sidebar_nodes(
        &mut self,
        path: String,
        named: Option<HashSet<String>>,
        cx: &mut Context<Self>,
    ) {
        self.next_file_request = self.next_file_request.wrapping_add(1);
        let request_id = self.next_file_request;
        self.pending_sidebar_requests
            .insert(path.clone(), request_id);
        // This reading covers what waited for one.
        self.sidebar_reading.follow_ups.remove(&path);
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let started = Instant::now();
        let recent = self
            .sidebar_reading
            .complete
            .get(&path)
            .is_some_and(|read| read.elapsed() < ARROWS_KEPT);
        let known = match (named, self.places.sidebar_nodes.get(&path)) {
            (Some(named), Some(nodes)) if recent => known_arrows(nodes, &named),
            _ => HashMap::new(),
        };
        let complete = known.is_empty();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result =
                    oxyde_fs::commands::sidebar::get_sidebar_nodes_known(path.clone(), known).await;
                handle.update(&mut cx, move |this, cx| {
                    if this.pending_sidebar_requests.get(&path) != Some(&request_id) {
                        return;
                    }
                    this.pending_sidebar_requests.remove(&path);
                    if complete && result.is_ok() {
                        this.sidebar_reading.complete.insert(path.clone(), started);
                    }
                    let follow_up = this.sidebar_reading.follow_ups.remove(&path);
                    match result {
                        Ok(nodes)
                            if this
                                .workspaces()
                                .any(|state| state.expanded_paths.contains(&path))
                                || this
                                    .places
                                    .drives
                                    .iter()
                                    .any(|drive| paths_match(&drive.path, &path)) =>
                        {
                            this.places.sidebar_nodes.insert(path.clone(), nodes);
                            this.refresh_sidebars();
                            this.reconcile_watchers(cx);
                            cx.notify();
                        }
                        Err(error) => {
                            this.places.sidebar_nodes.remove(&path);
                            this.refresh_sidebars();
                            cx.notify();
                            log::warn!("Cannot expand sidebar path {}: {error:?}", path);
                        }
                        Ok(_) => {}
                    }
                    if let Some(named) = follow_up {
                        if !this.ejecting_drive && this.shows_in_tree(&path) {
                            this.reread_sidebar_folder(path, named, cx);
                        }
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/sidebar_nodes.rs"]
mod tests;
