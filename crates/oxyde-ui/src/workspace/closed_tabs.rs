//! Recently closed tabs, reopened most recent first.

use super::history::keep_nearest;
use super::snapshots::without_duplicates;
use super::{PaneState, TabState, WorkspaceState};
use std::collections::VecDeque;

/// Tabs remembered for reopening, like a browser's recently closed list.
pub(crate) const CLOSED_TAB_HISTORY: usize = 25;

/// What a closed tab needs to come back where it was.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct ClosedTab {
    pane_id: String,
    index: usize,
    path: String,
    #[serde(default)]
    view_mode: super::ViewMode,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gallery: bool,
    #[serde(default)]
    group_mode: crate::date_groups::GroupMode,
    #[serde(default)]
    sort_column: super::SortColumn,
    #[serde(default)]
    sort_direction: super::SortDirection,
    #[serde(default)]
    back_stack: Vec<String>,
    #[serde(default)]
    forward_stack: Vec<String>,
}

/// Saved with the workspace, so the list outlives the session like the tabs' history.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct ClosedTabs(VecDeque<ClosedTab>);

impl ClosedTabs {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A list read back from disk, kept within the usual lengths.
    pub(super) fn restored(mut self) -> Self {
        self.0.truncate(CLOSED_TAB_HISTORY);
        for tab in &mut self.0 {
            keep_nearest(&mut tab.back_stack);
            keep_nearest(&mut tab.forward_stack);
        }
        self
    }
}

impl WorkspaceState {
    /// Remember a tab of `pane_id` at `index` before it closes. A tool is not a location,
    /// and a duplicate search is long to run again.
    pub(super) fn remember_closed_tab(&mut self, pane_id: &str, index: usize) {
        let Some(closed) = self.closed_tab(pane_id, index) else {
            return;
        };
        let history = &mut self.closed_tabs.0;
        history.push_front(closed);
        history.truncate(CLOSED_TAB_HISTORY);
    }

    fn closed_tab(&self, pane_id: &str, index: usize) -> Option<ClosedTab> {
        let tab = self.find_pane(pane_id)?.tabs.get(index)?;
        if tab.is_tool() || tab.is_duplicates() {
            return None;
        }
        Some(ClosedTab {
            pane_id: pane_id.to_string(),
            index,
            path: tab.path.clone(),
            view_mode: tab.view_mode,
            gallery: tab.gallery,
            group_mode: tab.group_mode,
            sort_column: tab.sort_column,
            sort_direction: tab.sort_direction,
            back_stack: without_duplicates(&tab.back_stack),
            forward_stack: without_duplicates(&tab.forward_stack),
        })
    }

    /// Remember the tabs of `closed`, a window that closes, as if each had closed here.
    pub(crate) fn remember_tabs_of(&mut self, closed: &WorkspaceState) {
        let mut tabs = Vec::new();
        closed.layout.visit_panes(&mut |pane| {
            for index in 0..pane.tabs.len() {
                tabs.push((pane.id.clone(), index));
            }
        });
        for (pane_id, index) in tabs {
            if let Some(closed_tab) = closed.closed_tab(&pane_id, index) {
                self.closed_tabs.0.push_front(closed_tab);
            }
        }
        self.closed_tabs.0.truncate(CLOSED_TAB_HISTORY);
    }

    /// Reopen the last closed tab in the pane it left, or else in the active pane,
    /// and return that pane with the tab's index.
    pub fn reopen_closed_tab(&mut self) -> Option<(String, usize)> {
        let closed = self.closed_tabs.0.pop_front()?;
        let usable = |pane: &PaneState| !pane.active_tab().is_tool();
        let pane_id = if self.find_pane(&closed.pane_id).is_some_and(usable) {
            closed.pane_id.clone()
        } else if self.find_pane(&self.active_pane_id).is_some_and(usable) {
            self.active_pane_id.clone()
        } else {
            let mut first = None;
            self.layout.visit_panes(&mut |pane| {
                if first.is_none() && usable(pane) {
                    first = Some(pane.id.clone())
                }
            });
            first?
        };
        let id = super::new_tab_id();
        let mut tab = TabState::new(id, closed.path);
        tab.opened_at = Some(std::time::Instant::now());
        tab.view_mode = closed.view_mode;
        tab.gallery = closed.gallery;
        tab.group_mode = closed.group_mode;
        tab.sort_column = closed.sort_column;
        tab.sort_direction = closed.sort_direction;
        tab.back_stack = closed.back_stack;
        tab.forward_stack = closed.forward_stack;
        let pane = self.find_pane_mut(&pane_id)?;
        let index = if pane_id == closed.pane_id {
            closed.index.min(pane.tabs.len())
        } else {
            pane.active_tab_index + 1
        };
        pane.tabs.insert(index, tab);
        pane.active_tab_index = index;
        self.active_pane_id = pane_id.clone();
        Some((pane_id, index))
    }
}

#[cfg(test)]
#[path = "tests/closed_tabs.rs"]
mod tests;
