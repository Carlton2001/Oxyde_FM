//! Keeps the table of a duplicates tab and the copies listed under it in step with what was
//! found, the filters and the selected group, all prepared off the UI thread.
use super::groups::{Group, GroupColumn, GroupId, Listing};
use super::view::GroupsView;
use super::{DuplicateResults, OxydeApp, SearchCancellation, Stage, TabState};
use crate::i18n::{I18n, Message};
use crate::workspace::{FileFilters, FileUpdate, TabLoadStatus};
use gpui::{point, px, Context};
use oxyde_platform_api::models::{DuplicateContent, FileEntry};
use oxyde_search::commands::duplicates::{is_one_file, Loss};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// What tells the copies listed apart: the folder of each.
#[derive(Clone)]
pub(crate) struct ListedCopies {
    listing: Arc<Listing>,
}

impl ListedCopies {
    /// The folder of the copy at `path`, from the search's start.
    pub(crate) fn folder(&self, path: &str, i18n: &I18n) -> String {
        let folder = self.listing.roots.folder(path);
        if folder.is_empty() {
            i18n.text(Message::DuplicateSearchedFolder).to_string()
        } else {
            oxyde_core::utils::path_text::display(&folder)
        }
    }
}

impl TabState {
    /// The table of a duplicates tab, once its search found some.
    pub(crate) fn duplicate_groups(&self) -> Option<&GroupsView> {
        self.shown_duplicates()
            .map(|results| &results.view)
            // The last group stays to say what became of it.
            .filter(|view| !view.shown.listing.groups.is_empty() || view.lost_group().is_some())
    }

    pub(super) fn duplicate_groups_mut(&mut self) -> Option<&mut GroupsView> {
        self.shown_duplicates_mut().map(|results| &mut results.view)
    }

    /// Whether `opening` is still the last group opened.
    pub(crate) fn opens_duplicates(&self, opening: u64) -> bool {
        self.shown_duplicates()
            .is_some_and(|results| results.view.opening == opening)
    }

    /// Whether anything narrows the groups listed.
    pub(crate) fn filters_duplicates(&self) -> bool {
        !self.search_text.trim().is_empty()
            || self.has_column_filters()
            || self
                .duplicate_groups()
                .is_some_and(|view| !view.ignored().is_empty())
    }

    /// Whether the search listed only files of the same contents.
    pub(crate) fn searched_duplicate_contents(&self) -> bool {
        self.shown_duplicates()
            .is_some_and(|results| results.options.by_content)
    }

    pub(crate) fn listed_copies(&self) -> Option<ListedCopies> {
        let view = self.duplicate_groups()?;
        Some(ListedCopies {
            listing: view.shown.listing.clone(),
        })
    }

    /// Back on its results, the tab filters them as when it left.
    pub(super) fn return_to_duplicates(&mut self) {
        let Some(view) = self.duplicate_groups_mut() else {
            return;
        };
        // The list was emptied on leaving.
        view.opened = None;
        view.followed = None;
        let criteria = view.criteria.clone();
        self.restore_filters(criteria.filters);
        self.search_text = criteria.text;
    }
}

/// Which groups of `listing` are one file under several names. Those of `known` are not
/// read again while they keep as many files.
fn one_file_groups(
    listing: &Listing,
    known: &HashMap<GroupId, (usize, bool)>,
    cancel: &AtomicBool,
) -> HashMap<GroupId, (usize, bool)> {
    let one = |group: &Group| {
        // Of several sizes or contents, they are several files.
        group.sizes.0 == group.sizes.1
            && group.content != DuplicateContent::Different
            && is_one_file(listing.files(group).map(|file| file.path.as_str()), cancel)
    };
    listing
        .groups
        .iter()
        .map(|group| {
            let known = known
                .get(&group.id)
                .filter(|(copies, _)| *copies == group.copies())
                .copied();
            (
                group.id,
                known.unwrap_or_else(|| (group.copies(), one(group))),
            )
        })
        .collect()
}

impl OxydeApp {
    /// Takes `listing` as what the search found, or what is left of it without the files
    /// `lost` since.
    pub(super) fn take_duplicates(
        &mut self,
        tab_id: &str,
        listing: Listing,
        lost: &HashMap<String, Loss>,
        cx: &mut Context<Self>,
    ) {
        let ours = self.taken_here(tab_id);
        let Some(results) = self.tab_mut(tab_id).and_then(|tab| tab.duplicates.as_mut()) else {
            return;
        };
        results.view.take_listing(listing, lost, ours);
        self.refresh_duplicate_groups(tab_id, cx);
        self.find_one_file_groups(tab_id, cx);
    }

    /// Filters and sorts the groups again, off the UI thread, until nothing changed
    /// meanwhile.
    pub(crate) fn refresh_duplicate_groups(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let (filters, text) = (FileFilters::from_tab(tab), tab.search_text.clone());
        // Elsewhere, the tab's filters are those of a folder.
        let here = tab.is_duplicates();
        // An open filter panel counts again among what the other filters keep.
        tab.invalidate_preparation();
        let Some(DuplicateResults { view, .. }) = &mut tab.duplicates else {
            return;
        };
        if here {
            view.criteria.filters = filters;
            view.criteria.text = text;
        }
        view.revision = view.revision.wrapping_add(1);
        if std::mem::replace(&mut view.refreshing, true) {
            return;
        }
        let id = tab_id.to_owned();
        cx.spawn(async move |_, cx| loop {
            let request = handle.update(cx, |this, _| {
                let view = &this.tab_mut(&id)?.duplicates.as_ref()?.view;
                Some((view.revision, view.listing.clone(), view.criteria.clone()))
            });
            let Some((revision, listing, criteria)) = request else {
                return;
            };
            let shown = tokio::task::spawn_blocking(move || {
                listing.shown(&criteria, chrono::Local::now().date_naive())
            })
            .await;
            let done = handle.update(cx, |this, cx| {
                let Some(view) = this
                    .tab_mut(&id)
                    .and_then(|tab| tab.duplicates.as_mut())
                    .map(|results| &mut results.view)
                else {
                    return true;
                };
                if view.revision != revision {
                    return false;
                }
                view.refreshing = false;
                match shown {
                    Ok(shown) => view.show(shown),
                    Err(error) => log::error!("Duplicates could not be listed: {error}"),
                }
                this.open_duplicate_group(&id, cx);
                true
            });
            if done {
                return;
            }
        })
        .detach();
        cx.notify();
    }

    /// Lists the copies of the selected group, unless they already are.
    pub(super) fn open_duplicate_group(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        cx.notify();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let Some(results) = tab.shown_duplicates_mut() else {
            return;
        };
        if !matches!(results.stage, Stage::Found { .. }) {
            return;
        }
        let view = &mut results.view;
        let listing = view.shown.listing.clone();
        let group = view.selected_group().map(|group| {
            let files: Vec<FileEntry> = listing.files(group).cloned().collect();
            (group.id, files)
        });
        let id = group.as_ref().map(|(id, _)| *id);
        let before = view.opened.as_ref().map(|(id, _)| *id);
        let listed = before.is_some()
            && before == id
            && view
                .opened
                .as_ref()
                .is_some_and(|(_, opened)| Arc::ptr_eq(opened, &listing));
        if !listed {
            view.opening = view.opening.wrapping_add(1);
            view.opened = id.map(|id| (id, listing));
        }
        let opening = view.opening;
        if let Some(search) = &mut tab.quick_search {
            search.running = false;
        }
        tab.load_status = TabLoadStatus::Ready;
        if listed {
            return;
        }
        if before != id {
            // Another group: nothing of the one before stays selected.
            tab.selected_paths.clear();
            tab.selection_anchor = None;
            tab.keyboard_cursor = None;
            tab.cursor_detached = false;
            tab.list_scroll
                .0
                .borrow()
                .base_handle
                .set_offset(point(px(0.0), px(0.0)));
        }
        let Some((_, files)) = group else {
            tab.clear_files();
            return;
        };
        let owner = super::super::file_preparation::Owner::Duplicates {
            id: tab_id.to_owned(),
            path: tab.path.clone(),
            opening,
        };
        cx.spawn(async move |_, cx| {
            let update = FileUpdate::Replace(files.into());
            super::super::file_preparation::prepare(&handle, cx, &owner, update).await;
        })
        .detach();
    }

    /// Looks for the groups that are one file under several names, whose copies take no
    /// room. The table does not wait for it: each file is opened.
    fn find_one_file_groups(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(results) = self.tab_mut(tab_id).and_then(|tab| tab.duplicates.as_mut()) else {
            return;
        };
        let view = &mut results.view;
        let (listing, known) = (view.listing.clone(), view.one_file.clone());
        let token = Arc::new(AtomicBool::new(false));
        view.linking = Some(Arc::new(SearchCancellation(token.clone())));
        let id = tab_id.to_owned();
        cx.spawn(async move |_, cx| {
            let cancel = token.clone();
            let found =
                tokio::task::spawn_blocking(move || one_file_groups(&listing, &known, &cancel))
                    .await;
            handle.update(cx, |this, cx| {
                let Some(view) = this
                    .tab_mut(&id)
                    .and_then(|tab| tab.duplicates.as_mut())
                    .map(|results| &mut results.view)
                else {
                    return;
                };
                // Another reading took its place.
                if view
                    .linking
                    .take_if(|linking| Arc::ptr_eq(&linking.0, &token))
                    .is_none()
                {
                    return;
                }
                if let Ok(found) = found {
                    view.one_file = Arc::new(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Changes the table of `tab_id`, then filters and sorts it again.
    fn change_duplicate_groups(
        &mut self,
        tab_id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut GroupsView),
    ) {
        if let Some(view) = self
            .tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
        {
            change(view);
            self.refresh_duplicate_groups(tab_id, cx);
        }
    }

    pub(crate) fn sort_duplicate_groups(
        &mut self,
        tab_id: &str,
        column: GroupColumn,
        cx: &mut Context<Self>,
    ) {
        self.change_duplicate_groups(tab_id, cx, |view| view.sort(column));
    }

    /// Shows or hides the tree of folders to leave out.
    pub(crate) fn toggle_duplicate_folders(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        self.change_duplicate_groups(tab_id, cx, |view| {
            view.criteria.folders = !view.criteria.folders
        });
    }

    pub(crate) fn toggle_ignored_duplicates(
        &mut self,
        tab_id: &str,
        folder: &str,
        cx: &mut Context<Self>,
    ) {
        self.change_duplicate_groups(tab_id, cx, |view| view.toggle_ignored(folder));
    }

    pub(crate) fn toggle_duplicate_folder(
        &mut self,
        tab_id: &str,
        folder: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
        {
            view.toggle_unfolded(folder);
        }
        cx.notify();
    }

    pub(crate) fn select_duplicate_group(
        &mut self,
        tab_id: &str,
        group: GroupId,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
        {
            view.select(Some(group));
        }
        self.open_duplicate_group(tab_id, cx);
    }

    /// Gives the table and the copies below their first shares of the height again.
    pub(crate) fn share_duplicate_groups(&mut self, tab_id: &str) {
        if let Some(view) = self
            .tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
        {
            view.share = super::view::TABLE_SHARE;
        }
    }

    /// Where the table ends in the window, for its separator's drag.
    pub(crate) fn duplicate_groups_edge(&mut self, tab_id: &str) -> Option<f32> {
        self.tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
            .map(|view| view.edge())
    }

    /// Ends the table of the tab `pane_id` shows at `edge`, in the window.
    pub(in crate::app) fn resize_duplicate_groups(&mut self, pane_id: &str, edge: f32) {
        if let Some(view) = self
            .state
            .find_pane_mut(pane_id)
            .and_then(|pane| pane.active_tab_mut().duplicate_groups_mut())
        {
            view.resize(edge);
        }
    }

    /// Empties the text of the filter field, its other filters staying.
    pub(crate) fn clear_duplicate_text(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        tab.search_text.clear();
        if let Some(input) = tab.search_input.clone() {
            input.update(cx, |input, cx| input.set_content(String::new(), cx));
        }
        self.refresh_duplicate_groups(tab_id, cx);
    }

    /// Shows every group again.
    pub(crate) fn clear_duplicate_filters(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.clear_column_filters();
            if let Some(view) = tab.duplicate_groups_mut() {
                view.criteria.ignored.clear();
            }
        }
        self.reset_filter_panel(cx);
        self.clear_duplicate_text(tab_id, cx);
    }
}

#[cfg(test)]
#[path = "tests/listing.rs"]
mod tests;
