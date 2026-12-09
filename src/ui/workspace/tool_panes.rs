//! Tabs that are not locations, the Viewer and the settings: each owns its pane, which
//! never becomes the active pane, and stays out of tab history and transfers.
use super::{TabState, WorkspaceState};

/// Whether `path` names a tool tab rather than a location.
pub(crate) fn is_tool_path(path: &str) -> bool {
    path == super::viewer::VIEWER_PATH || path == super::settings::SETTINGS_PATH
}

impl TabState {
    /// The Viewer or the settings: a tab owning its pane, with nothing to list.
    pub(crate) fn is_tool(&self) -> bool {
        is_tool_path(&self.path)
    }
}

impl WorkspaceState {
    /// The first tab matching `kind`, whichever pane holds it.
    pub(super) fn tool_tab_id(&self, kind: fn(&TabState) -> bool) -> Option<String> {
        let mut found = None;
        self.layout.visit_panes(&mut |pane| {
            if let Some(tab) = pane.tabs.iter().find(|tab| kind(tab)) {
                found = Some(tab.id.clone());
            }
        });
        found
    }

    pub(crate) fn is_tool_pane(&self, pane_id: &str) -> bool {
        self.find_pane(pane_id)
            .is_some_and(|pane| pane.active_tab().is_tool())
    }

    /// Whether a tab of `pane_id` offers to close: a tool's always does, and an explorer
    /// tab unless it is the last one. A tool's pane is not an explorer: beside it,
    /// closing the last explorer tab would only open a new one in its place.
    pub(crate) fn can_close_tabs_of(&self, pane_id: &str) -> bool {
        let mut explorer_panes = 0;
        self.layout.visit_panes(&mut |pane| {
            explorer_panes += usize::from(!pane.active_tab().is_tool());
        });
        self.find_pane(pane_id).is_some_and(|pane| {
            pane.active_tab().is_tool() || explorer_panes > 1 || pane.tabs.len() > 1
        })
    }

    /// The pane holding the tab `tab_id`.
    pub(crate) fn pane_of_tab(&self, tab_id: &str) -> Option<String> {
        let mut found = None;
        self.layout.visit_panes(&mut |pane| {
            if pane.tabs.iter().any(|tab| tab.id == tab_id) {
                found = Some(pane.id.clone());
            }
        });
        found
    }

    /// A tool's pane is never the active pane: its commands act on itself while the
    /// explorer pane keeps the selection, keyboard and toolbar actions.
    pub(crate) fn keep_explorer_active(&mut self, previous: &str) {
        if !self.is_tool_pane(&self.active_pane_id) {
            return;
        }
        if self.find_pane(previous).is_some() && !self.is_tool_pane(previous) {
            self.active_pane_id = previous.to_string();
            return;
        }
        let mut fallback = None;
        self.layout.visit_panes(&mut |pane| {
            if fallback.is_none() && !pane.active_tab().is_tool() {
                fallback = Some(pane.id.clone());
            }
        });
        if let Some(pane) = fallback {
            self.active_pane_id = pane;
        }
    }

    /// A tool always owns its pane; enforce this below every UI drop handler.
    pub(crate) fn can_merge_tab(&self, source: &str, index: usize, target: &str) -> bool {
        let Some(tab) = self.find_pane(source).and_then(|pane| pane.tabs.get(index)) else {
            return false;
        };
        let Some(pane) = self.find_pane(target) else {
            return false;
        };
        !tab.is_tool() && !pane.tabs.iter().any(TabState::is_tool)
    }
}
