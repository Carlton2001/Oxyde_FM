//! What a quick or advanced search found, kept with its tab: a finished operation, a return
//! or a refresh reads these files again rather than searching again.
use super::{within, OxydeApp, ResultsView};
use crate::app::file_preparation::{prepare, Owner};
use crate::app::search::{QuickSearchState, SearchCancellation};
use crate::workspace::{FileFilters, FileUpdate, SelectedPaths, TabLoadStatus, TabState};
use gpui::{Context, Pixels, Point};
use oxyde_core::utils::path_text::{decode, encode};
use oxyde_platform_api::models::FileEntry;
use oxyde_search::commands::search::read_again;
use std::collections::{HashMap, HashSet};
use std::path::is_separator;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The settings a search ran under: under others, its files are searched again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct Asked {
    hidden: bool,
    system: bool,
}

#[derive(Clone)]
pub(super) struct Found {
    /// Everything found, what was deleted since included: undone, a deletion brings it back.
    files: Arc<Vec<FileEntry>>,
    search: QuickSearchState,
    left: Option<Left>,
}

/// The list as its tab left it, to find it again on the way back.
#[derive(Clone)]
struct Left {
    files: Arc<Vec<FileEntry>>,
    shown: Arc<Vec<FileEntry>>,
    filters: FileFilters,
    selected: SelectedPaths,
    anchor: Option<String>,
    cursor: Option<String>,
    scrolled: Point<Pixels>,
}

impl Left {
    fn of(tab: &TabState) -> Self {
        Self {
            files: tab.files.clone(),
            shown: tab.cached_filtered_files.clone(),
            filters: FileFilters::from_tab(tab),
            selected: tab.selected_paths.clone(),
            anchor: tab.selection_anchor.clone(),
            cursor: tab.keyboard_cursor.clone(),
            scrolled: tab.list_scroll.0.borrow().base_handle.offset(),
        }
    }
}

/// Where `path` went, itself or with the folder of `moved` it was in.
fn moved_to(path: &str, moved: &HashMap<&str, &str>) -> Option<String> {
    let mut ancestor = path;
    loop {
        if let Some(to) = moved.get(ancestor) {
            return Some(format!("{to}{}", &path[ancestor.len()..]));
        }
        ancestor = &ancestor[..ancestor.rfind(is_separator)?];
    }
}

impl Found {
    /// Adds what was renamed or moved under its new path, unless it left the folder searched.
    /// The former path stays known, for the move to be undone.
    fn follow(&mut self, moved: &HashMap<&str, &str>) {
        let root = self.search.root.trim_end_matches(is_separator);
        // Only what went into the folder searched, or took it along, can change the
        // results: most moves are elsewhere, and the list is not walked for them.
        if !moved
            .values()
            .any(|to| within(to, root) || within(root, to.trim_end_matches(is_separator)))
        {
            return;
        }
        let mut renamed: Vec<(usize, FileEntry)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(index, file)| {
                let path = moved_to(&file.path, moved).filter(|path| within(path, root))?;
                let name = decode(&path).file_name()?.to_string_lossy().into_owned();
                let archive_path = file.archive_path.as_ref().map(|archive| {
                    moved_to(&encode(archive), moved)
                        .map_or_else(|| archive.clone(), |path| Arc::new(decode(&path)))
                });
                let file = FileEntry {
                    name,
                    path,
                    archive_path,
                    ..file.clone()
                };
                Some((index, file))
            })
            .collect();
        if renamed.is_empty() {
            return;
        }
        let known: HashSet<&str> = self.files.iter().map(|file| file.path.as_str()).collect();
        renamed.retain(|(_, file)| !known.contains(file.path.as_str()));
        let archives = &mut self.search.archives;
        let stamps: Vec<_> = archives
            .iter()
            .filter_map(|(path, stamp)| {
                let path = moved_to(&encode(path), moved)?;
                Some((decode(&path), stamp.clone()))
            })
            .collect();
        archives.extend(stamps);
        let files = Arc::make_mut(&mut self.files);
        for (index, file) in renamed {
            // Only the case changed: where it does not count, both paths would name the file.
            if file.path.to_lowercase() == files[index].path.to_lowercase() {
                files[index] = file;
            } else {
                files.push(file);
            }
        }
    }
}

impl TabState {
    /// The search ended or was stopped: what it found is kept from now on. Tells whether an
    /// operation ended meanwhile, for the files to be read again.
    pub(in crate::app) fn keep_found(&mut self) -> bool {
        let (files, search) = (self.files.clone(), self.quick_search.clone());
        let (Some(search), Some(results)) = (search, self.results_mut()) else {
            return false;
        };
        results.found = Some(Found {
            files,
            search,
            left: None,
        });
        std::mem::take(&mut results.outdated)
    }

    /// The tab goes elsewhere: its results wait for its return, unless the search was not
    /// over.
    pub(in crate::app) fn leave_results(&mut self) {
        if self.results().is_none() {
            return;
        }
        let left = Left::of(self);
        match self.results.as_mut().and_then(|view| view.found.as_mut()) {
            Some(found) => found.left = Some(left),
            None => self.results = None,
        }
    }

    /// Back on its results, the tab lists them at once as it left them.
    fn return_to_results(&mut self) {
        let Some(found) = self.results_mut().and_then(|view| view.found.as_mut()) else {
            return;
        };
        let search = QuickSearchState {
            cancellation: Default::default(),
            ..found.search.clone()
        };
        let (files, left) = (found.files.clone(), found.left.take());
        self.search_text = search.query.clone();
        self.quick_search = Some(search);
        self.load_status = TabLoadStatus::Ready;
        let Some(left) = left else {
            self.files = files;
            return;
        };
        self.files = left.files;
        self.cached_filtered_files = left.shown;
        if !self.keep_filters {
            self.restore_filters(left.filters);
        }
        self.selected_paths = left.selected;
        self.selection_anchor = left.anchor;
        self.keyboard_cursor = left.cursor;
        self.list_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(left.scrolled);
    }

    /// The results another tab on the same location lists, never those of a search under way.
    pub(crate) fn results_for_another_tab(&self) -> Option<ResultsView> {
        let view = self.results()?;
        let mut found = view.found.clone()?;
        found.left = Some(Left {
            selected: Default::default(),
            anchor: None,
            cursor: None,
            scrolled: Default::default(),
            ..Left::of(self)
        });
        Some(view.for_another_tab(found))
    }

    /// Whether the item at `path` can be listed here: in its folder, or among results.
    pub(in crate::app) fn can_list(&self, path: &str) -> bool {
        self.results().is_some()
            || std::path::Path::new(path).parent() == Some(std::path::Path::new(&self.path))
    }

    /// What Oxyde renamed or moved, from and to, stays among the results.
    fn follow_results(&mut self, moved: &HashMap<&str, &str>) {
        if let Some(found) = self.results.as_mut().and_then(|view| view.found.as_mut()) {
            found.follow(moved);
        }
    }
}

impl OxydeApp {
    pub(in crate::app) fn asked(&self) -> Asked {
        Asked {
            hidden: self.show_hidden,
            system: self.show_system,
        }
    }

    /// Lists the tab of a quick or advanced search: searches the first time, then only reads
    /// again what was found, since any finished operation lists every tab anew.
    pub(in crate::app) fn request_results(
        &mut self,
        pane_id: &str,
        index: usize,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let asked = self.asked();
        let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .and_then(|pane| pane.tabs.get_mut(index))
            .filter(|tab| tab.path == path)
        else {
            return;
        };
        let id = tab.id.clone();
        let returning = tab.quick_search.is_none();
        let running = tab
            .quick_search
            .as_ref()
            .is_some_and(|search| search.running && !search.cancellation.0.load(Ordering::Relaxed));
        let Some(results) = tab
            .results_mut()
            .filter(|results| results.asked == asked && (running || results.found.is_some()))
        else {
            self.request_quick_search(pane_id, index, path, cx);
            return;
        };
        if running {
            results.outdated = true;
            return;
        }
        if returning {
            tab.return_to_results();
            self.forget_listing(&id);
            // What was last read shows at once, before the files are read again.
            self.prepare_current_tab(id.clone(), cx);
        }
        self.read_results_again(&id, cx);
        cx.notify();
    }

    /// Reads again, off the UI thread, what the search of `tab_id` found. Only the last
    /// reading asked for counts.
    pub(in crate::app) fn read_results_again(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let Some(found) = tab.results().and_then(|view| view.found.as_ref()) else {
            return;
        };
        let (files, archives) = (found.files.clone(), found.search.archives.clone());
        let root = decode(&found.search.root);
        let Some(search) = &mut tab.quick_search else {
            return;
        };
        let token = Arc::new(AtomicBool::new(false));
        search.cancellation.0.store(true, Ordering::Relaxed);
        search.cancellation = Arc::new(SearchCancellation(token.clone()));
        let id = tab.id.clone();
        let owner = Owner::Search {
            id: id.clone(),
            path: tab.path.clone(),
            cancellation: token.clone(),
        };
        cx.spawn(async move |_, cx| {
            let read = move || read_again(&root, &files, &archives, &token);
            if let Ok(Some(left)) = tokio::task::spawn_blocking(read).await {
                if prepare(&handle, cx, &owner, FileUpdate::Replace(left.into())).await {
                    handle.update(cx, |this, cx| this.reveal_renamed_result(&id, cx));
                }
            }
        })
        .detach();
    }

    /// Shows the result just renamed at its new place in the order.
    fn reveal_renamed_result(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let mut width = None;
        self.state.layout.visit_panes(&mut |pane| {
            if pane.tabs.iter().any(|tab| tab.id == tab_id) {
                width = self.pane_sizes.get(&pane.id).map(|size| size.width);
            }
        });
        let width = width.unwrap_or(self.list_width);
        if let Some(tab) = self.tab_mut(tab_id) {
            crate::app::rename::reveal_renamed_item(tab, width);
            cx.notify();
        }
    }

    /// F5 on a search that was stopped or failed starts it again; on results, it only reads
    /// the files again.
    pub(in crate::app) fn retry_unfinished_search(&mut self, tab_id: &str) {
        self.retry_unfinished_duplicates(tab_id);
        if let Some(view) = self.tab_mut(tab_id).and_then(TabState::results_mut) {
            view.found.take_if(|found| found.search.stopped);
        }
    }

    /// Whether a tab keeps what a search found, for a move to be followed there.
    pub(in crate::app) fn keeps_results(&mut self) -> bool {
        let mut keeps = false;
        for state in self.workspaces_mut() {
            state.layout.visit_panes(&mut |pane| {
                keeps |= pane.tabs.iter().any(|tab| {
                    let results = tab.results.as_ref();
                    results.is_some_and(|view| view.found.is_some())
                });
            });
        }
        keeps
    }

    /// What Oxyde renamed or moved, from and to, stays among the results of every tab.
    pub(in crate::app) fn follow_in_results(&mut self, moved: &[(String, String)]) {
        if moved.is_empty() {
            return;
        }
        let moved: HashMap<&str, &str> = moved
            .iter()
            .map(|(from, to)| (from.as_str(), to.as_str()))
            .collect();
        for state in self.workspaces_mut() {
            state.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    tab.follow_results(&moved);
                }
            });
        }
    }
}

#[cfg(test)]
#[path = "tests/found.rs"]
mod tests;
