//! The main windows saved between runs: each one's tabs, sidebar and place on screen,
//! and the one active last. Before several windows, Oxyde saved one workspace
//! (`workspace_state`) and one placement (`window_placement`): read when no session
//! is saved yet, and no longer written.
//!
//! A window closed while others stay leaves the session, unless they all close
//! together: the desktop's Quit (GNOME's, Windows' Close all windows) closes them one
//! by one, each soon after the one before, and the last one's close keeps them all.

use super::super::OxydeApp;
use crate::ui::workspace::{SavedWorkspace, WorkspaceState};
use oxyde_config::models::config::WindowPlacement;
use oxyde_config::models::AppConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How soon after the one before a browsing window closes to close with it.
const CLOSING_TOGETHER: Duration = Duration::from_secs(1);

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SavedSession {
    pub(crate) windows: Vec<SavedWindow>,
    /// The window active last, which comes back in front.
    #[serde(default)]
    pub(crate) active: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SavedWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) placement: Option<WindowPlacement>,
    pub(crate) workspace: SavedWorkspace,
}

/// The browsing windows closed last while others stayed, each soon after the one before.
#[derive(Default)]
pub(crate) struct ClosingWindows(Vec<(Instant, SavedWindow)>);

impl ClosingWindows {
    /// `saved` closed at `at`: it follows the others unless they closed too long before.
    fn note(&mut self, at: Instant, saved: SavedWindow) {
        if self
            .0
            .last()
            .is_some_and(|(last, _)| at.saturating_duration_since(*last) > CLOSING_TOGETHER)
        {
            self.0.clear();
        }
        self.0.push((at, saved));
    }

    /// The windows that close together with one closing at `now`, in the order they
    /// closed; none when the last of them closed too long before.
    fn take_together(&mut self, now: Instant) -> Vec<SavedWindow> {
        let closing = std::mem::take(&mut self.0);
        if closing
            .last()
            .is_some_and(|(last, _)| now.saturating_duration_since(*last) <= CLOSING_TOGETHER)
        {
            closing.into_iter().map(|(_, saved)| saved).collect()
        } else {
            Vec::new()
        }
    }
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
            windows.extend(self.closed_with_last.iter().cloned());
            active = windows.len();
            windows.push(match &self.windowless {
                Some(fields) => parked(fields),
                None => current(),
            });
        }
        SavedSession { windows, active }
    }

    /// Notes `closed`, a browsing window that closed while others stay, in case they
    /// all close together.
    pub(crate) fn note_closing_window(&mut self, closed: &super::WindowFields) {
        let saved = saved_window(
            &closed.state,
            closed.sidebar_width,
            closed.sidebar_collapsed,
            closed.window_placement,
        );
        self.closing_windows.note(Instant::now(), saved);
    }

    /// The last browsing window closes: the windows that closed just before it, each
    /// soon after the one before, stay in the session with it. True when there are.
    pub(crate) fn keep_windows_closed_together(&mut self) -> bool {
        self.closed_with_last = self.closing_windows.take_together(Instant::now());
        !self.closed_with_last.is_empty()
    }

    /// A browsing window opens again: the session is the windows open from now on.
    pub(crate) fn forget_windows_closed_together(&mut self) {
        self.closing_windows = ClosingWindows::default();
        self.closed_with_last.clear();
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
mod tests;
