//! The tab of the main window that lists what a duplicate search found: the search itself,
//! and what keeps its list true without searching again.
mod banner;
mod comparison;
mod last_copy;
mod opening;

use super::search::{QuickSearchState, SearchCancellation};
use super::OxydeApp;
use crate::i18n::Message;
use crate::workspace::{FileUpdate, TabLoadStatus, TabState};
use gpui::Context;
use oxyde_platform_api::models::FileEntry;
use oxyde_search::commands::duplicates::{
    find_duplicates, still_duplicated, DuplicateSearchOptions, DuplicateSearchState, FoundFile,
    Shown,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What marks a duplicate search among the `search://` locations.
const KIND: &str = "duplicates";

/// The location of a tab listing the duplicates found in `roots`.
pub(crate) fn duplicates_path(roots: &[String], options: DuplicateSearchOptions) -> String {
    format!(
        "search://{}",
        serde_json::to_string(&(KIND, roots, options)).expect("duplicate search options")
    )
}

pub(crate) fn parse_duplicates_path(path: &str) -> Option<(Vec<String>, DuplicateSearchOptions)> {
    let (kind, roots, options): (String, _, _) =
        serde_json::from_str(path.strip_prefix("search://")?).ok()?;
    (kind == KIND).then_some((roots, options))
}

/// Read for every tab at each frame: it only looks at how the location starts, which no
/// other search does, its second value being a text.
pub(crate) fn is_duplicates_path(path: &str) -> bool {
    path.strip_prefix("search://[\"")
        .and_then(|rest| rest.strip_prefix(KIND))
        .is_some_and(|rest| rest.starts_with("\",["))
}

/// What a duplicate search found, kept beside the listing: the tab may go to a file's
/// folder and come back without searching again.
#[derive(Clone)]
pub(crate) struct DuplicateResults {
    path: String,
    options: DuplicateSearchOptions,
    stage: Stage,
    check: Option<Check>,
    /// The groups whose contents are being compared.
    comparing: HashMap<u32, Arc<SearchCancellation>>,
    /// Groups and files listed by the last check, whatever the filters show.
    groups: usize,
    files: usize,
}

#[derive(Clone)]
enum Stage {
    Searching(Arc<DuplicateSearchState>),
    Stopped,
    Failed,
    Found {
        /// Every file found, those deleted since included: undone, a deletion brings them
        /// back.
        files: Arc<Vec<FoundFile>>,
        unreadable: usize,
    },
}

/// Files being read again; `again` when the results changed meanwhile.
#[derive(Clone)]
struct Check {
    cancellation: Arc<AtomicBool>,
    again: bool,
}

impl DuplicateResults {
    fn searching(
        path: String,
        options: DuplicateSearchOptions,
    ) -> (Self, Arc<DuplicateSearchState>) {
        let search = Arc::new(DuplicateSearchState::new());
        let results = Self {
            path,
            options,
            stage: Stage::Searching(search.clone()),
            check: None,
            comparing: HashMap::new(),
            groups: 0,
            files: 0,
        };
        (results, search)
    }

    fn found(&self) -> Option<&Arc<Vec<FoundFile>>> {
        match &self.stage {
            Stage::Found { files, .. } => Some(files),
            _ => None,
        }
    }

    fn is_searching(&self, search: &Arc<DuplicateSearchState>) -> bool {
        matches!(&self.stage, Stage::Searching(current) if Arc::ptr_eq(current, search))
    }

    fn count(&mut self, listed: &[FileEntry]) {
        let groups: HashSet<u32> = listed
            .iter()
            .filter_map(|file| file.duplicate)
            .map(|member| member.group)
            .collect();
        self.groups = groups.len();
        self.files = listed.len();
    }

    /// A renamed file is still a copy unless names are compared. Its former name stays
    /// known too, for the renaming to be undone.
    fn follow_renamed_file(&mut self, old_path: &str, new_path: &str) {
        if self.options.by_name {
            return;
        }
        if let Stage::Found { files, .. } = &mut self.stage {
            let Some(mut renamed) = files.iter().find(|file| file.path == old_path).cloned() else {
                return;
            };
            if !files.iter().any(|file| file.path == new_path) {
                renamed.path = new_path.to_owned();
                Arc::make_mut(files).push(renamed);
            }
        }
    }

    /// What another tab on the same location takes: finished results, never a search or a
    /// comparison under way.
    pub(crate) fn for_another_tab(&self) -> Option<Self> {
        self.found()?;
        Some(Self {
            check: None,
            comparing: HashMap::new(),
            ..self.clone()
        })
    }
}

impl TabState {
    /// Whether the tab lists duplicates now.
    pub(crate) fn is_duplicates(&self) -> bool {
        is_duplicates_path(&self.path)
    }

    /// The results of the search the tab shows, not those kept while it is elsewhere.
    fn shown_duplicates(&self) -> Option<&DuplicateResults> {
        self.duplicates
            .as_ref()
            .filter(|results| results.path == self.path)
    }

    fn shown_duplicates_mut(&mut self) -> Option<&mut DuplicateResults> {
        self.duplicates
            .as_mut()
            .filter(|results| results.path == self.path)
    }

    /// Why a duplicates tab without error lists nothing.
    pub(crate) fn no_duplicates_message(&self) -> Message {
        match self.shown_duplicates().map(|results| &results.stage) {
            Some(Stage::Stopped) => Message::DuplicateStopped,
            _ => Message::DuplicateEmpty,
        }
    }

    pub(crate) fn follow_renamed_duplicate(&mut self, old_path: &str, new_path: &str) {
        if let Some(results) = &mut self.duplicates {
            results.follow_renamed_file(old_path, new_path);
        }
    }

    /// The token of what the tab lists, which leaving the location cancels.
    fn duplicates_token(&mut self, token: Arc<AtomicBool>, running: bool) {
        self.quick_search = Some(QuickSearchState {
            root: String::new(),
            query: String::new(),
            running,
            limited: false,
            archive_warnings: Default::default(),
            content_warnings: Default::default(),
            cancellation: Arc::new(SearchCancellation(token)),
        });
    }
}

impl OxydeApp {
    /// Lists a duplicates tab: searches the first time, then only reads again the files
    /// found, since any finished operation lists every tab anew.
    pub(super) fn request_duplicates(
        &mut self,
        pane_id: &str,
        index: usize,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some((roots, options)) = parse_duplicates_path(&path) else {
            return;
        };
        let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .and_then(|pane| pane.tabs.get_mut(index))
            .filter(|tab| tab.path == path)
        else {
            return;
        };
        let id = tab.id.clone();
        match tab.shown_duplicates().map(|results| &results.stage) {
            // Leaving the tab cancelled its search; coming back starts it again.
            Some(Stage::Searching(search)) if !search.0.load(Ordering::Relaxed) => return,
            None | Some(Stage::Searching(_)) => {
                self.search_duplicates(&id, path, roots, options, cx);
                return;
            }
            Some(Stage::Stopped) => tab.load_status = TabLoadStatus::Ready,
            Some(Stage::Failed) => {
                tab.load_status = TabLoadStatus::Error(Message::QuickSearchFailed)
            }
            Some(Stage::Found { .. }) => {}
        }
        if tab.quick_search.is_none() {
            tab.duplicates_token(Default::default(), false);
        }
        self.check_duplicates(&id, cx);
        cx.notify();
    }

    /// F5 on a search that was stopped or failed starts it again; on results, it only
    /// reads the files again.
    pub(super) fn retry_unfinished_duplicates(&mut self, tab_id: &str) {
        if let Some(tab) = self.tab_mut(tab_id) {
            if matches!(
                tab.shown_duplicates().map(|results| &results.stage),
                Some(Stage::Stopped | Stage::Failed)
            ) {
                tab.duplicates = None;
            }
        }
    }

    fn search_duplicates(
        &mut self,
        tab_id: &str,
        path: String,
        roots: Vec<String>,
        options: DuplicateSearchOptions,
        cx: &mut Context<Self>,
    ) {
        let shown = Shown {
            hidden: self.show_hidden,
            system: self.show_system,
        };
        self.pending_file_requests.remove(tab_id);
        if let Some(listing) = self.listing_cancels.remove(tab_id) {
            listing.store(true, Ordering::Release);
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let (results, search) = DuplicateResults::searching(path.clone(), options);
        tab.duplicates = Some(results);
        tab.duplicates_token(search.0.clone(), true);
        tab.clear_files();
        tab.collapsed_groups.clear();
        tab.selected_paths.clear();
        tab.selection_anchor = None;
        tab.load_status = TabLoadStatus::Loading;
        self.show_duplicates_progress(tab_id.to_owned(), search.clone(), cx);
        let id = tab_id.to_owned();
        let runtime = tokio::runtime::Handle::current();
        let worker = {
            let search = search.clone();
            cx.background_executor().spawn(async move {
                let groups = runtime.block_on(find_duplicates(&search, roots, options, shown))?;
                let entries: Vec<FileEntry> =
                    groups.into_iter().flat_map(|group| group.files).collect();
                let found: Vec<FoundFile> = entries.iter().filter_map(FoundFile::of).collect();
                Ok::<_, oxyde_core::models::CommandError>((entries, found))
            })
        };
        cx.spawn(async move |_, cx| {
            let result = worker.await;
            // Recorded before the list is prepared: leaving the tab then loses nothing.
            let entries = handle.update(cx, |this, cx| {
                let tab = this.tab_mut(&id)?;
                let results = tab
                    .duplicates
                    .as_mut()
                    .filter(|results| results.is_searching(&search))?;
                if search.0.load(Ordering::Relaxed) {
                    return None;
                }
                cx.notify();
                match result {
                    Ok((entries, found)) => {
                        let unreadable = search.1.lock().map_or(0, |progress| progress.unreadable);
                        results.stage = Stage::Found {
                            files: Arc::new(found),
                            unreadable,
                        };
                        results.count(&entries);
                        Some(entries)
                    }
                    Err(error) => {
                        log::warn!("Duplicate search failed: {error}");
                        results.stage = Stage::Failed;
                        if let Some(search) = &mut tab.quick_search {
                            search.running = false;
                        }
                        tab.load_status = TabLoadStatus::Error(Message::QuickSearchFailed);
                        None
                    }
                }
            });
            let Some(entries) = entries else {
                return;
            };
            let owner = super::file_preparation::Owner::Search {
                id: id.clone(),
                path: path.clone(),
                cancellation: search.0.clone(),
            };
            let update = FileUpdate::Replace(entries.into());
            if super::file_preparation::prepare(&handle, cx, &owner, update).await {
                handle.update(cx, |this, cx| {
                    if let Some(tab) = this.tab_mut(&id).filter(|tab| tab.path == path) {
                        if let Some(search) = &mut tab.quick_search {
                            search.running = false;
                        }
                        tab.load_status = TabLoadStatus::Ready;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Redraws the banner's counts while `search` runs.
    fn show_duplicates_progress(
        &self,
        id: String,
        search: Arc<DuplicateSearchState>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            let searching = this.update(cx, |this, cx| {
                let searching = !search.0.load(Ordering::Relaxed)
                    && this.tab_mut(&id).is_some_and(|tab| {
                        tab.shown_duplicates()
                            .is_some_and(|results| results.is_searching(&search))
                    });
                if searching {
                    cx.notify();
                }
                searching
            });
            if !searching.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    fn stop_duplicate_search(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(tab_id) {
            if let Some(results) = tab.shown_duplicates_mut() {
                if let Stage::Searching(search) = &results.stage {
                    search.0.store(true, Ordering::Relaxed);
                    results.stage = Stage::Stopped;
                    tab.duplicates_token(Default::default(), false);
                    tab.load_status = TabLoadStatus::Ready;
                }
            }
        }
        cx.notify();
    }

    /// Reads again the files found, off the UI thread, and lists those that remain copies.
    fn check_duplicates(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let (Some(search), path) = (&tab.quick_search, tab.path.clone()) else {
            return;
        };
        let cancellation = search.cancellation.0.clone();
        let Some(results) = tab.shown_duplicates_mut() else {
            return;
        };
        let Some(found) = results.found().cloned() else {
            return;
        };
        if let Some(check) = &mut results.check {
            check.again = true;
            return;
        }
        results.check = Some(Check {
            cancellation: cancellation.clone(),
            again: false,
        });
        let by_size = results.options.by_size;
        let id = tab_id.to_owned();
        cx.spawn(async move |_, cx| {
            let entries = {
                let (found, cancellation) = (found.clone(), cancellation.clone());
                tokio::task::spawn_blocking(move || {
                    still_duplicated(&found, by_size, &cancellation)
                })
                .await
                .ok()
                .flatten()
            };
            if let Some(entries) = entries {
                let current = handle.update(cx, |this, _| {
                    this.tab_mut(&id)
                        .and_then(TabState::shown_duplicates_mut)
                        .filter(|results| {
                            results.found().is_some_and(|now| Arc::ptr_eq(now, &found))
                        })
                        .map(|results| results.count(&entries))
                        .is_some()
                });
                if current {
                    let owner = super::file_preparation::Owner::Search {
                        id: id.clone(),
                        path: path.clone(),
                        cancellation: cancellation.clone(),
                    };
                    let update = FileUpdate::Replace(entries.into());
                    super::file_preparation::prepare(&handle, cx, &owner, update).await;
                }
            }
            handle.update(cx, |this, cx| {
                let Some(tab) = this.tab_mut(&id) else {
                    return;
                };
                let Some(results) = &mut tab.duplicates else {
                    return;
                };
                // Another search may have taken the tab, with checks of its own.
                let Some(check) = results
                    .check
                    .take_if(|check| Arc::ptr_eq(&check.cancellation, &cancellation))
                else {
                    return;
                };
                let changed = results.found().is_some_and(|now| !Arc::ptr_eq(now, &found));
                if tab.path == path {
                    if check.again || changed {
                        this.check_duplicates(&id, cx);
                    } else {
                        if let Some(search) = &mut tab.quick_search {
                            search.running = false;
                        }
                        tab.load_status = TabLoadStatus::Ready;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "duplicate_tab/tests/paths.rs"]
mod path_tests;
#[cfg(test)]
#[path = "duplicate_tab/tests/results.rs"]
mod result_tests;
