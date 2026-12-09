//! The main windows saved between runs: each one's tabs, sidebar and place on screen,
//! and the one active last. Before several windows, Oxyde saved one workspace
//! (`workspace_state`) and one placement (`window_placement`): read when no session
//! is saved yet, and no longer written.

use super::super::OxydeApp;
use crate::ui::workspace::{SavedWorkspace, WorkspaceState};
use oxyde_lib::models::{config::WindowPlacement, AppConfig};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SavedSession {
    pub(crate) windows: Vec<SavedWindow>,
    /// The window active last, which comes back in front.
    #[serde(default)]
    pub(crate) active: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SavedWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) placement: Option<WindowPlacement>,
    pub(crate) workspace: SavedWorkspace,
}

/// A main window to open as it was saved.
pub(crate) struct RestoredWindow {
    pub(crate) state: WorkspaceState,
    pub(crate) sidebar_width: f32,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) placement: Option<WindowPlacement>,
}

/// The main windows `config` saved, at least one, and which was active.
pub(crate) fn restore(config: &AppConfig) -> (Vec<RestoredWindow>, usize) {
    if let Some(value) = &config.session {
        match serde_json::from_value::<SavedSession>(value.clone()) {
            Ok(session) => {
                let (windows, active) = restore_session(session);
                if !windows.is_empty() {
                    return (windows, active);
                }
            }
            Err(error) => log::warn!("Cannot restore saved session: {error:?}"),
        }
    }
    (vec![restore_single(config)], 0)
}

fn restore_session(session: SavedSession) -> (Vec<RestoredWindow>, usize) {
    let mut windows = Vec::new();
    let mut active = 0;
    let mut panes = HashSet::new();
    for (index, saved) in session.windows.into_iter().enumerate() {
        let Some(window) = restored(saved.workspace, saved.placement) else {
            continue;
        };
        // Panes are found by identifier across windows: a copied one cannot come back.
        let ids = pane_ids(&window.state);
        if ids.iter().any(|id| panes.contains(id)) {
            log::warn!("Skipping a saved window whose panes another one already has");
            continue;
        }
        panes.extend(ids);
        if index == session.active {
            active = windows.len();
        }
        windows.push(window);
    }
    (windows, active)
}

/// The one window Oxyde saved before several, or a new one.
fn restore_single(config: &AppConfig) -> RestoredWindow {
    let workspace = config.workspace_state.clone().and_then(|value| {
        serde_json::from_value::<SavedWorkspace>(value)
            .inspect_err(|error| log::warn!("Cannot restore saved workspace: {error:?}"))
            .ok()
    });
    workspace
        .and_then(|workspace| restored(workspace, config.window_placement))
        .unwrap_or_else(|| RestoredWindow {
            state: WorkspaceState::new(),
            sidebar_width: 260.0,
            sidebar_collapsed: false,
            placement: config.window_placement,
        })
}

fn restored(
    workspace: SavedWorkspace,
    placement: Option<WindowPlacement>,
) -> Option<RestoredWindow> {
    let sidebar_collapsed = workspace.sidebar_collapsed;
    let (state, sidebar_width) = WorkspaceState::from_saved_snapshot(workspace)?;
    Some(RestoredWindow {
        state,
        sidebar_width,
        sidebar_collapsed,
        placement,
    })
}

fn pane_ids(state: &WorkspaceState) -> Vec<String> {
    let mut ids = Vec::new();
    state
        .layout
        .visit_panes(&mut |pane| ids.push(pane.id.clone()));
    ids
}

fn saved_window(
    state: &WorkspaceState,
    sidebar_width: f32,
    sidebar_collapsed: bool,
    placement: Option<WindowPlacement>,
) -> SavedWindow {
    let mut workspace = state.saved_snapshot(sidebar_width);
    workspace.sidebar_collapsed = sidebar_collapsed;
    SavedWindow {
        placement,
        workspace,
    }
}

impl OxydeApp {
    /// Every browsing window as it is now, in the order they opened; without one, the
    /// window the last one left. File choosers' windows are not the session's.
    pub(crate) fn saved_session(&self) -> SavedSession {
        let current = || {
            saved_window(
                &self.state,
                self.sidebar_width,
                self.sidebar_collapsed,
                self.window_placement,
            )
        };
        let parked = |fields: &super::WindowFields| {
            saved_window(
                &fields.state,
                fields.sidebar_width,
                fields.sidebar_collapsed,
                fields.window_placement,
            )
        };
        let front = self
            .browsing_windows()
            .max_by_key(|main| main.activated)
            .map(|main| main.handle.window_id());
        let mut windows = Vec::new();
        let mut active = 0;
        for main in self.browsing_windows() {
            if Some(main.handle.window_id()) == front {
                active = windows.len();
            }
            windows.push(match &main.parked {
                Some(fields) => parked(fields),
                None => current(),
            });
        }
        if windows.is_empty() {
            windows.push(match &self.windowless {
                Some(fields) => parked(fields),
                None => current(),
            });
        }
        SavedSession { windows, active }
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
mod tests;
