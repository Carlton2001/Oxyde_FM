//! Oxyde's main windows, several per process as in Explorer, all rendered by the one
//! `OxydeApp`. Each keeps its own tabs and sidebar (`WindowFields`): the window being
//! drawn, receiving input or running one of its callbacks has them on `OxydeApp`, put
//! there by GPUI's window scope (`App::observe_window_scope`, an Oxyde patch); outside
//! any window, the last one activated has them. Code that answers later, away from the
//! window it started in, finds that window again by the tab or pane it is for.

mod fields;
pub(crate) mod lifecycle;
pub(crate) mod session;
mod tab_drag;
mod tab_transfer;

pub(crate) use fields::WindowFields;
use gpui::{AnyWindowHandle, App, Entity, Subscription, WindowId};
#[cfg(target_os = "windows")]
pub(crate) use tab_drag::OutsideTabDrop;

use super::OxydeApp;
use crate::ui::workspace::WorkspaceState;

/// A main window. Its fields wait in `parked` while another window's are on `OxydeApp`.
pub(crate) struct MainWindow {
    handle: AnyWindowHandle,
    parked: Option<WindowFields>,
    /// What follows this window (activation, bounds, focus), dropped with it.
    subscriptions: Vec<Subscription>,
    /// When it was last activated, in activations since start: the most recent is in front.
    activated: u64,
}

/// Counts main window activations (`MainWindow::activated`).
static ACTIVATIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_activation() -> u64 {
    ACTIVATIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

impl MainWindow {
    pub(crate) fn handle(&self) -> AnyWindowHandle {
        self.handle
    }
}

/// Keeps `app`'s fields on the window GPUI works in.
pub(crate) fn follow_window_scope(app: &Entity<OxydeApp>, cx: &mut App) {
    cx.observe_window_scope(app, |app, window| app.follow_scope(window));
}

impl OxydeApp {
    /// The main windows, in the order they opened.
    pub(crate) fn main_windows(&self) -> &[MainWindow] {
        &self.main_windows
    }

    /// The main window last activated, which takes what no window asks for: folders
    /// another launch hands over, prompts.
    pub(crate) fn active_main_window(&self) -> Option<AnyWindowHandle> {
        let id = self.last_active_window.or(self.current_window)?;
        self.main_windows
            .iter()
            .find(|main| main.handle.window_id() == id)
            .or_else(|| self.main_windows.last())
            .map(MainWindow::handle)
    }

    pub(crate) fn is_main_window(&self, window: WindowId) -> bool {
        self.main_windows
            .iter()
            .any(|main| main.handle.window_id() == window)
    }

    /// The window whose fields are on `OxydeApp`.
    pub(crate) fn current_main_window(&self) -> Option<AnyWindowHandle> {
        let id = self.current_window?;
        self.main_windows
            .iter()
            .find(|main| main.handle.window_id() == id)
            .map(MainWindow::handle)
    }

    /// Records `window` as a main window. The first one takes the fields `OxydeApp`
    /// holds; another starts from `fields`.
    pub(crate) fn add_main_window(
        &mut self,
        window: AnyWindowHandle,
        fields: Option<WindowFields>,
    ) {
        let first = self.current_window.is_none();
        self.main_windows.push(MainWindow {
            handle: window,
            parked: if first { None } else { fields },
            subscriptions: Vec::new(),
            activated: next_activation(),
        });
        if first {
            self.current_window = Some(window.window_id());
        }
        self.last_active_window = Some(window.window_id());
        self.enter_window(window.window_id());
    }

    /// The saved windows still to open after the first, and which of all was active.
    pub(crate) fn take_pending_windows(&mut self) -> (Vec<WindowFields>, usize) {
        (
            std::mem::take(&mut self.pending_windows),
            self.pending_active,
        )
    }

    /// The session is saved as it stands: the windows closing to quit stay in it.
    pub(crate) fn end_session(&mut self) {
        self.session_final = true;
    }

    /// Ties `subscription` to the main window `window`: it ends when the window closes.
    pub(crate) fn follow_main_window(&mut self, window: WindowId, subscription: Subscription) {
        if let Some(main) = self
            .main_windows
            .iter_mut()
            .find(|main| main.handle.window_id() == window)
        {
            main.subscriptions.push(subscription);
        }
    }

    /// Forgets a closed main window and returns its fields, unless it is the last one:
    /// Oxyde then keeps them, which a main window opened later shows again.
    pub(crate) fn forget_main_window(&mut self, window: WindowId) -> Option<WindowFields> {
        let index = self
            .main_windows
            .iter()
            .position(|main| main.handle.window_id() == window)?;
        if self.main_windows.len() > 1 && self.current_window == Some(window) {
            let other = self
                .main_windows
                .iter()
                .map(|main| main.handle.window_id())
                .find(|id| *id != window);
            if let Some(other) = other {
                self.enter_window(other);
            }
        }
        let removed = self.main_windows.remove(index);
        if removed.parked.is_none() {
            // The last window: its fields stay on `OxydeApp`, without a window.
            self.current_window = None;
        }
        if self.last_active_window == Some(window) {
            self.last_active_window = self.current_window;
        }
        removed.parked
    }

    /// Lists the tabs each pane of the current window shows: a window that just opened.
    pub(crate) fn request_shown_tabs(&mut self, cx: &mut gpui::Context<Self>) {
        let mut requests = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            requests.push((
                pane.id.clone(),
                pane.active_tab_index,
                pane.active_tab().path.clone(),
            ));
        });
        for (pane_id, index, path) in requests {
            self.request_tab_files(&pane_id, index, path, false, cx);
        }
    }

    pub(crate) fn main_window_activated(&mut self, window: WindowId) {
        if let Some(main) = self
            .main_windows
            .iter_mut()
            .find(|main| main.handle.window_id() == window)
        {
            main.activated = next_activation();
            self.last_active_window = Some(window);
        }
    }

    /// The main windows, the one activated or raised last first: front to back, as far
    /// as Oxyde knows.
    pub(crate) fn main_windows_front_to_back(&self) -> Vec<AnyWindowHandle> {
        let mut windows: Vec<_> = self.main_windows.iter().collect();
        windows.sort_by_key(|main| std::cmp::Reverse(main.activated));
        windows.into_iter().map(MainWindow::handle).collect()
    }

    /// Counts `window`, raised without being activated, as in front of the others.
    /// Returns false when it already was.
    #[cfg(target_os = "windows")]
    pub(crate) fn main_window_raised(&mut self, window: WindowId) -> bool {
        let front = self.main_windows.iter().map(|main| main.activated).max();
        match self
            .main_windows
            .iter_mut()
            .find(|main| main.handle.window_id() == window)
        {
            Some(main) if Some(main.activated) != front => {
                main.activated = next_activation();
                true
            }
            _ => false,
        }
    }

    fn follow_scope(&mut self, window: Option<WindowId>) {
        let target = window
            .filter(|window| self.is_main_window(*window))
            .or(self.last_active_window);
        if let Some(target) = target {
            self.enter_window(target);
        }
    }

    /// Puts `window`'s fields on `OxydeApp`; false when it is not a main window.
    pub(crate) fn enter_window(&mut self, window: WindowId) -> bool {
        if self.current_window == Some(window) {
            return true;
        }
        let Some(target) = self
            .main_windows
            .iter()
            .position(|main| main.handle.window_id() == window)
        else {
            return false;
        };
        let Some(mut fields) = self.main_windows[target].parked.take() else {
            return false;
        };
        fields.swap(self);
        let current = self.current_window.and_then(|current| {
            self.main_windows
                .iter()
                .position(|main| main.handle.window_id() == current)
        });
        if let Some(current) = current {
            self.main_windows[current].parked = Some(fields);
        }
        self.current_window = Some(window);
        true
    }

    /// Back in `window`, the current one when a task started (`current_window`): false
    /// when it has closed since. Without a window, the task answers to whichever is on.
    pub(crate) fn return_to_window(&mut self, window: Option<WindowId>) -> bool {
        window.is_none_or(|window| self.enter_window(window))
    }

    /// Puts on `OxydeApp` the window holding the tab `tab_id`; false when no window has it.
    pub(crate) fn enter_window_of_tab(&mut self, tab_id: &str) -> bool {
        if has_tab(&self.state, tab_id) {
            return true;
        }
        let window = self.main_windows.iter().find_map(|main| {
            let fields = main.parked.as_ref()?;
            has_tab(fields.state(), tab_id).then(|| main.handle.window_id())
        });
        window.is_some_and(|window| self.enter_window(window))
    }

    /// The tab `tab_id`, in whichever window holds it, whose fields it puts on
    /// `OxydeApp`: results that arrive later find their tab with it.
    pub(crate) fn tab_mut(&mut self, tab_id: &str) -> Option<&mut crate::ui::workspace::TabState> {
        if !self.enter_window_of_tab(tab_id) {
            return None;
        }
        self.state.find_tab_mut(tab_id)
    }

    /// Puts on `OxydeApp` the window holding the pane `pane_id`; false when no window has it.
    pub(crate) fn enter_window_of_pane(&mut self, pane_id: &str) -> bool {
        if self.state.find_pane(pane_id).is_some() {
            return true;
        }
        let window = self.main_windows.iter().find_map(|main| {
            let fields = main.parked.as_ref()?;
            fields
                .state()
                .find_pane(pane_id)
                .is_some()
                .then(|| main.handle.window_id())
        });
        window.is_some_and(|window| self.enter_window(window))
    }

    /// Runs `apply` in each main window in turn, its fields on `OxydeApp`, then puts the
    /// current window's back. Without a window (a file chooser alone), `apply` runs once.
    pub(crate) fn for_each_main_window(
        &mut self,
        cx: &mut gpui::Context<Self>,
        mut apply: impl FnMut(&mut Self, &mut gpui::Context<Self>),
    ) {
        let start = self.current_window;
        let windows: Vec<_> = self
            .main_windows
            .iter()
            .map(|main| main.handle.window_id())
            .collect();
        if windows.len() < 2 {
            apply(self, cx);
            return;
        }
        for window in windows {
            if self.enter_window(window) {
                apply(self, cx);
            }
        }
        if let Some(start) = start {
            self.enter_window(start);
        }
    }

    /// Every main window's workspace, the current one first.
    pub(crate) fn workspaces(&self) -> impl Iterator<Item = &WorkspaceState> {
        std::iter::once(&self.state).chain(
            self.main_windows
                .iter()
                .filter_map(|main| main.parked.as_ref().map(WindowFields::state)),
        )
    }

    /// Every main window's workspace, the current one first.
    pub(crate) fn workspaces_mut(&mut self) -> impl Iterator<Item = &mut WorkspaceState> {
        std::iter::once(&mut self.state).chain(
            self.main_windows
                .iter_mut()
                .filter_map(|main| main.parked.as_mut().map(WindowFields::state_mut)),
        )
    }

    /// Rebuilds every window's sidebar rows from the places and its unfolded folders.
    pub(crate) fn refresh_sidebars(&mut self) {
        self.state.refresh_sidebar(&self.places);
        for main in &mut self.main_windows {
            if let Some(fields) = main.parked.as_mut() {
                fields.state_mut().refresh_sidebar(&self.places);
            }
        }
    }
}

fn has_tab(state: &WorkspaceState, tab_id: &str) -> bool {
    let mut found = false;
    state
        .layout
        .visit_panes(&mut |pane| found |= pane.tabs.iter().any(|tab| tab.id == tab_id));
    found
}
