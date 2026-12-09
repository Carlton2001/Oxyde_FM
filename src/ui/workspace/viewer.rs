use super::{TabLoadStatus, TabState, WorkspaceState};

pub(crate) const VIEWER_PATH: &str = "viewer://";

impl TabState {
    pub(crate) fn is_viewer(&self) -> bool {
        self.path == VIEWER_PATH
    }
}

impl WorkspaceState {
    /// At most one Viewer exists; a second request is ignored.
    pub(crate) fn add_viewer(&mut self) -> Option<String> {
        if self.viewer_tab_id().is_some() {
            return None;
        }
        let previous = self.active_pane_id.clone();
        let pane_id = self.add_panel_right()?;
        let tab = self.find_pane_mut(&pane_id)?.active_tab_mut();
        tab.path = VIEWER_PATH.into();
        tab.load_status = TabLoadStatus::Ready;
        let id = tab.id.clone();
        self.keep_explorer_active(&previous);
        Some(id)
    }

    pub(crate) fn viewer_tab_id(&self) -> Option<String> {
        self.tool_tab_id(TabState::is_viewer)
    }
}

#[cfg(test)]
#[path = "tests/viewer.rs"]
mod tests;
