//! A tab leaving its main window for another, with its listing, selection and history.

use super::{LayoutNode, PaneState, TabState, WorkspaceState};

impl WorkspaceState {
    /// Whether the tab `index` of `pane_id` may leave: a location, and not the last one
    /// this workspace shows.
    pub(crate) fn can_detach_tab(&self, pane_id: &str, index: usize) -> bool {
        let Some(tab) = self
            .find_pane(pane_id)
            .and_then(|pane| pane.tabs.get(index))
        else {
            return false;
        };
        if tab.is_viewer() {
            return false;
        }
        let mut others = 0;
        self.layout.visit_panes(&mut |pane| {
            others += pane
                .tabs
                .iter()
                .filter(|other| !other.is_viewer() && other.id != tab.id)
                .count();
        });
        others > 0
    }

    /// Takes the tab out; a pane it leaves empty goes with it.
    pub(crate) fn detach_tab(&mut self, pane_id: &str, index: usize) -> Option<TabState> {
        if !self.can_detach_tab(pane_id, index) {
            return None;
        }
        let pane = self.find_pane_mut(pane_id)?;
        let active_id = pane.active_tab().id.clone();
        let tab = pane.tabs.remove(index);
        if pane.tabs.is_empty() {
            self.remove_pane_by_id(pane_id);
        } else {
            pane.active_tab_index = pane
                .tabs
                .iter()
                .position(|tab| tab.id == active_id)
                .unwrap_or_else(|| index.min(pane.tabs.len() - 1));
        }
        Some(tab)
    }

    /// A workspace showing `tab` alone.
    pub(crate) fn with_tab(tab: TabState) -> Self {
        let pane = PaneState::new(tab);
        let mut state = Self::new();
        state.active_pane_id = pane.id.clone();
        state.layout = LayoutNode::Pane(Box::new(pane));
        state
    }
}

#[cfg(test)]
#[path = "tests/tab_transfer.rs"]
mod tests;
