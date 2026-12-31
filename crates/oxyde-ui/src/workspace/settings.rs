//! The settings' tab, alone in a pane at the right of the panes, one per main window.
use super::{new_tab_id, LayoutAxis, LayoutNode, PaneState, TabState, WorkspaceState};

pub(crate) const SETTINGS_PATH: &str = "settings://";

/// Bounds of the share of the panes' width the settings take when they open.
const MIN_SHARE: f32 = 0.05;
const MAX_SHARE: f32 = 0.6;

impl TabState {
    pub(crate) fn is_settings(&self) -> bool {
        self.path == SETTINGS_PATH
    }
}

impl WorkspaceState {
    /// Opens the settings in a pane of their own after every other, the Viewer's included, taking `share` of
    /// the panes' width; the active pane stays. A second request is ignored.
    pub(crate) fn add_settings(&mut self, share: f32) -> Option<String> {
        if self.settings_tab_id().is_some() {
            return None;
        }
        let tab = TabState::new(new_tab_id(), SETTINGS_PATH.into());
        let id = tab.id.clone();
        let node = LayoutNode::Pane(Box::new(PaneState::new(tab)));
        let share = if share.is_finite() {
            share.clamp(MIN_SHARE, MAX_SHARE)
        } else {
            MIN_SHARE
        };
        // A layout that is not a row of panes becomes the only pane of one.
        if !matches!(
            self.layout,
            LayoutNode::Split {
                axis: LayoutAxis::Horizontal,
                ..
            }
        ) {
            let row = LayoutNode::Split {
                id: format!("split-{}", uuid::Uuid::new_v4()),
                axis: LayoutAxis::Horizontal,
                children: Vec::new(),
                weights: Vec::new(),
            };
            let previous = std::mem::replace(&mut self.layout, row);
            if let LayoutNode::Split {
                children, weights, ..
            } = &mut self.layout
            {
                children.push(previous);
                weights.push(1.0);
            }
        }
        if let LayoutNode::Split {
            children, weights, ..
        } = &mut self.layout
        {
            let total: f32 = weights.iter().sum();
            children.push(node);
            weights.push(total * share / (1.0 - share));
        }
        Some(id)
    }

    pub(crate) fn settings_tab_id(&self) -> Option<String> {
        self.tool_tab_id(TabState::is_settings)
    }
}

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
