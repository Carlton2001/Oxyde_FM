//! The tab of the main window that lists what a duplicate search found: the search itself,
//! and what keeps its list true without searching again.
mod comparison;
mod consulted;
mod groups;
mod keys;
mod last_copy;
mod listing;
mod navigation_bar;
mod opening;
mod view;

pub(crate) use consulted::LostFiles;
pub(crate) use groups::{Group, GroupColumn};
pub(crate) use keys::{group_size_text, group_types_text};
pub(crate) use last_copy::{CheckedDeletions, CopiesToKeep};
pub(crate) use view::{GroupWidths, GroupsView};

use super::search::{QuickSearchState, SearchCancellation};
use super::OxydeApp;
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, Message};
use crate::workspace::{TabLoadStatus, TabState};
use gpui::{Context, SharedString};
use groups::Listing;
use oxyde_platform_api::models::FileEntry;
use oxyde_search::commands::duplicates::{
    add_missed, find_duplicates, still_duplicated, take_back, DuplicateSearchOptions,
    DuplicateSearchState, DuplicateStage, DuplicatesProgress, FoundFile, Shown,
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
    /// Files found that were renamed from Oxyde, under their former names.
    renamed: HashSet<String>,
    /// All the renames followed, for the deletions that wait.
    renames: last_copy::Renames,
    /// Files gone when the contents of their group were compared: one that comes back makes
    /// it a group not compared.
    missed: Vec<FoundFile>,
    view: GroupsView,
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
        online_only: usize,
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
            renamed: HashSet::new(),
            renames: Default::default(),
            missed: Vec::new(),
            view: GroupsView::default(),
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

    /// `renames` are followed in their order.
    fn follow_renamed_files(&mut self, renames: &[(String, String)]) {
        let Stage::Found { files, .. } = &mut self.stage else {
            return;
        };
        let renamed = follow_renames(files, renames, self.options.by_name);
        if !renamed.is_empty() {
            let mut known = self.renames.lock().unwrap_or_else(|e| e.into_inner());
            known.extend_from_slice(renames);
        }
        self.renamed.extend(renamed);
    }

    /// What another tab on the same location takes: finished results, never a search or a
    /// comparison under way.
    pub(crate) fn for_another_tab(&self) -> Option<Self> {
        self.found()?;
        Some(Self {
            check: None,
            comparing: HashMap::new(),
            view: self.view.for_another_tab(),
            ..self.clone()
        })
    }
}

/// A renamed file is still a copy unless names are compared. Its former name stays known too,
/// for the renaming to be undone: returns those of the files renamed.
fn follow_renames<'a>(
    files: &mut Arc<Vec<FoundFile>>,
    renames: &'a [(String, String)],
    by_name: bool,
) -> HashSet<String> {
    let mut former = HashSet::new();
    // Where the files list the paths of the batch, read once for all of it.
    let named: HashSet<&'a str> = renames
        .iter()
        .flat_map(|(old, new)| [old.as_str(), new.as_str()])
        .collect();
    let mut places: HashMap<&'a str, usize> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        if let Some(path) = named.get(file.path.as_str()) {
            places.entry(*path).or_insert(index);
        }
    }
    for (old_path, new_path) in renames {
        let Some(&index) = places.get(old_path.as_str()) else {
            continue;
        };
        // Names are compared without their case.
        let same_name = old_path.to_lowercase() == new_path.to_lowercase();
        // Windows finds the file under both, which would make two copies of it; that also
        // serves to undo the renaming.
        if cfg!(windows) && same_name {
            Arc::make_mut(files)[index].path = new_path.to_owned();
            places.remove(old_path.as_str());
            places.insert(new_path, index);
            continue;
        }
        let mut renamed = files[index].clone();
        former.insert(old_path.to_owned());
        if by_name && !same_name {
            continue;
        }
        if !places.contains_key(new_path.as_str()) {
            renamed.path = new_path.to_owned();
            places.insert(new_path, files.len());
            Arc::make_mut(files).push(renamed);
        }
    }
    former
}

/// « Comparing content: 37,200 / 43,595 »
fn progress_text(progress: &DuplicatesProgress, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set(
        "current",
        format_number(progress.current as u64, i18n.language()),
    );
    args.set(
        "total",
        format_number(progress.total as u64, i18n.language()),
    );
    i18n.text_with_args(
        if progress.stage == DuplicateStage::Scanning {
            Message::DuplicateScanning
        } else {
            Message::DuplicateHashing
        },
        &args,
    )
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

    /// How far the search of a duplicates tab is, in the list's place until it ends.
    pub(crate) fn duplicates_progress(&self, i18n: &I18n) -> SharedString {
        match self.shown_duplicates().map(|results| &results.stage) {
            Some(Stage::Searching(search)) => search
                .1
                .lock()
                .ok()
                .map(|progress| progress_text(&progress, i18n)),
            _ => None,
        }
        .unwrap_or_else(|| i18n.text(Message::QuickSearchRunning))
    }

    /// Why a duplicates tab without error lists nothing.
    pub(crate) fn no_duplicates_message(&self) -> Message {
        match self.shown_duplicates().map(|results| &results.stage) {
            Some(Stage::Stopped) => Message::ResultsStopped,
            _ => Message::DuplicateEmpty,
        }
    }

    pub(crate) fn follow_renamed_duplicate(&mut self, old_path: &str, new_path: &str) {
        if self.duplicates.is_some() {
            self.follow_renamed_duplicates(&[(old_path.to_owned(), new_path.to_owned())]);
        }
    }

    pub(crate) fn follow_renamed_duplicates(&mut self, renames: &[(String, String)]) {
        if let Some(results) = &mut self.duplicates {
            results.follow_renamed_files(renames);
        }
    }

    /// Gone once the search under way is over.
    pub(super) fn duplicates_running(&self) -> Option<std::sync::Weak<AtomicBool>> {
        match &self.shown_duplicates()?.stage {
            Stage::Searching(search) => Some(Arc::downgrade(&search.0)),
            _ => None,
        }
    }

    /// The token of what the tab lists, which leaving the location cancels.
    fn duplicates_token(&mut self, token: Arc<AtomicBool>, running: bool) {
        self.quick_search = Some(QuickSearchState {
            running,
            cancellation: Arc::new(SearchCancellation(token)),
            ..Default::default()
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
            tab.return_to_duplicates();
            tab.duplicates_token(Default::default(), false);
            // What was last read shows at once, before the files are read again.
            self.open_duplicate_group(&id, cx);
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
        self.forget_listing(tab_id);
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
                let searched = roots.clone();
                let groups =
                    runtime.block_on(find_duplicates(&search, searched, options, shown))?;
                let entries: Vec<FileEntry> =
                    groups.into_iter().flat_map(|group| group.files).collect();
                let found: Vec<FoundFile> = entries.iter().filter_map(FoundFile::of).collect();
                Ok::<_, oxyde_core::models::CommandError>((Listing::new(entries, &roots), found))
            })
        };
        cx.spawn(async move |_, cx| {
            let result = worker.await;
            handle.update(cx, |this, cx| {
                let Some(tab) = this.tab_mut(&id) else {
                    return;
                };
                let Some(results) = tab
                    .duplicates
                    .as_mut()
                    .filter(|results| results.is_searching(&search))
                else {
                    return;
                };
                if search.0.load(Ordering::Relaxed) {
                    return;
                }
                cx.notify();
                match result {
                    Ok((listing, found)) => {
                        let (unreadable, online_only) =
                            search.1.lock().map_or((0, 0), |progress| {
                                (progress.unreadable, progress.online_only)
                            });
                        results.stage = Stage::Found {
                            files: Arc::new(found),
                            unreadable,
                            online_only,
                        };
                        this.take_duplicates(&id, listing, &HashMap::new(), cx);
                        this.regions.groups_wanted = true;
                    }
                    Err(error) => {
                        log::warn!("Duplicate search failed: {error}");
                        results.stage = Stage::Failed;
                        if let Some(search) = &mut tab.quick_search {
                            search.running = false;
                        }
                        tab.load_status = TabLoadStatus::Error(Message::QuickSearchFailed);
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Redraws the progress while `search` runs.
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

    pub(super) fn stop_duplicate_search(&mut self, tab_id: &str, cx: &mut Context<Self>) {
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
        let missed = results.missed.clone();
        let by_size = results.options.by_size;
        let roots = parse_duplicates_path(&path)
            .map(|(roots, _)| roots)
            .unwrap_or_default();
        let id = tab_id.to_owned();
        cx.spawn(async move |_, cx| {
            let mut found = found;
            let left = {
                let (found, cancellation) = (found.clone(), cancellation.clone());
                tokio::task::spawn_blocking(move || {
                    let (back, lost) = take_back(missed, by_size);
                    let found = if back.is_empty() {
                        found
                    } else {
                        let mut all = found.to_vec();
                        add_missed(&mut all, back, by_size);
                        Arc::new(all)
                    };
                    let mut left = still_duplicated(&found, by_size, &cancellation)?;
                    for (path, loss) in lost {
                        left.lost.entry(path).or_insert(loss);
                    }
                    Some((found, Listing::new(left.entries, &roots), left.lost))
                })
                .await
                .ok()
                .flatten()
            };
            if let Some((known, listing, lost)) = left {
                handle.update(cx, |this, cx| {
                    let Some(results) = this
                        .tab_mut(&id)
                        .and_then(TabState::shown_duplicates_mut)
                        .filter(|results| {
                            results.found().is_some_and(|now| Arc::ptr_eq(now, &found))
                        })
                    else {
                        return;
                    };
                    // With their listing: a deletion asked from a group shown as identical
                    // must not count on a file brought back, which nothing was compared to.
                    results.know(known.clone());
                    found = known;
                    this.take_duplicates(&id, listing, &lost, cx);
                });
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
                if tab.path == path && (check.again || changed) {
                    this.check_duplicates(&id, cx);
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
#[cfg(test)]
pub(crate) use result_tests::test_group;
