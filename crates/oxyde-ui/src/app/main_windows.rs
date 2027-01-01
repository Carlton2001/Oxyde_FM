//! Oxyde's main windows, several per process as in Explorer, all rendered by the one
//! `OxydeApp`. Each keeps its own tabs and sidebar (`WindowFields`): the window being
//! drawn, receiving input or running one of its callbacks has them on `OxydeApp`, put
//! there by GPUI's window scope (`App::observe_window_scope`, an Oxyde patch); outside
//! any window, the last one activated has them. Code that answers later, away from the
//! window it started in, finds that window again by the tab or pane it is for.

mod fields;
pub mod lifecycle;
pub(crate) mod presence;
pub(crate) mod session;
mod tab_drag;
mod tab_transfer;

pub(crate) use fields::WindowFields;
use gpui::{AnyWindowHandle, App, Entity, Subscription, WindowId};
#[cfg(target_os = "windows")]
pub(crate) use tab_drag::OutsideTabDrop;

use super::OxydeApp;
use crate::workspace::WorkspaceState;
use oxyde_config::models::config::WindowPlacement;

/// A main window. Its fields wait in `parked` while another window's are on `OxydeApp`.
pub(crate) struct MainWindow {
    handle: AnyWindowHandle,
    parked: Option<WindowFields>,
    /// What follows this window (activation, bounds, focus), dropped with it.
    subscriptions: Vec<Subscription>,
    /// When it was last activated, in activations since start: the most recent is in front.
    activated: u64,
    /// Whether it can be seen (`presence`).
    seen: bool,
    /// A file chooser's window, which browses for an application rather than the
    /// session: it saves nothing, takes no tab and receives no folder.
    chooser: bool,
    /// The window whose action asked for this file chooser, when Oxyde asked.
    asked_by: Option<WindowId>,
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
pub fn follow_window_scope(app: &Entity<OxydeApp>, cx: &mut App) {
    cx.observe_window_scope(app, |app, window| app.follow_scope(window));
}

impl OxydeApp {
    /// The main windows that browse for the user, in the order they opened.
    pub(crate) fn browsing_windows(&self) -> impl Iterator<Item = &MainWindow> {
        self.main_windows.iter().filter(|main| !main.chooser)
    }

    pub(crate) fn browsing_window_count(&self) -> usize {
        self.browsing_windows().count()
    }

    /// The browsing window activated last, which takes the folders another launch hands
    /// over.
    pub(crate) fn active_browsing_window(&self) -> Option<AnyWindowHandle> {
        self.browsing_windows()
            .max_by_key(|main| main.activated)
            .map(MainWindow::handle)
    }

    /// The sidebar's width in `window`, wherever its fields are.
    pub(crate) fn window_sidebar_width(&self, window: WindowId) -> Option<f32> {
        if self.current_window == Some(window) {
            return Some(self.sidebar_width);
        }
        self.main_windows
            .iter()
            .find(|main| main.handle.window_id() == window)?
            .parked
            .as_ref()
            .map(|fields| fields.sidebar_width)
    }

    /// Whether a file chooser waits for the user, which keeps Oxyde running.
    pub(crate) fn chooser_open(&self) -> bool {
        self.main_windows.iter().any(|main| main.chooser)
    }

    /// The file chooser Oxyde opened for an action of `window`, still open: it keeps
    /// `window` open, as Windows destroys an owned window with its owner.
    pub(crate) fn chooser_asked_by(&self, window: WindowId) -> Option<AnyWindowHandle> {
        self.main_windows
            .iter()
            .find(|main| main.asked_by == Some(window))
            .map(MainWindow::handle)
    }

    /// A file chooser Oxyde opened for one of its own actions, still open.
    pub(crate) fn own_chooser(&self) -> Option<AnyWindowHandle> {
        self.main_windows
            .iter()
            .find(|main| main.asked_by.is_some())
            .map(MainWindow::handle)
    }

    /// The form of `window`, when it is a file chooser's, wherever its fields are.
    pub(crate) fn window_chooser_form(
        &self,
        window: WindowId,
    ) -> Option<Entity<crate::app::file_chooser::ChooserForm>> {
        if self.current_window == Some(window) {
            return self.chooser_form();
        }
        self.main_windows
            .iter()
            .find(|main| main.handle.window_id() == window)?
            .parked
            .as_ref()?
            .chooser
            .as_ref()
            .map(|mode| mode.form())
    }

    /// Whether `window` is a file chooser's, still open.
    pub(crate) fn is_open_chooser(&self, window: Option<WindowId>) -> bool {
        window.is_some_and(|window| {
            self.main_windows
                .iter()
                .any(|main| main.chooser && main.handle.window_id() == window)
        })
    }

    /// The main window what is reported now comes from: the one an operation started
    /// in while its outcome is handled, else the current one.
    pub(crate) fn reporting_window(&self) -> Option<WindowId> {
        self.reporting.or(self.current_window)
    }

    /// Runs `report` with what it reports coming from `window`, the one an operation
    /// started in, rather than from the window the user is in now.
    pub(crate) fn reporting_from<R>(
        &mut self,
        window: Option<WindowId>,
        report: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = std::mem::replace(&mut self.reporting, window);
        let result = report(self);
        self.reporting = previous;
        result
    }

    /// Whether the current window shows what `origin` reported: the window it comes
    /// from, or the active browsing window once that one has closed. A file chooser
    /// shows only its own reports.
    pub(crate) fn shows_report_of(&self, origin: Option<WindowId>) -> bool {
        if self.chooser.is_some() {
            origin.is_some() && origin == self.current_window
        } else {
            self.current_window.is_some()
                && self.report_window(origin).map(|window| window.window_id())
                    == self.current_window
        }
    }

    /// Whether the current window shows the progress of `operation`: see
    /// `shows_report_of`, for the window it started in.
    pub(crate) fn shows_progress_of(&self, operation: &str) -> bool {
        self.shows_report_of(self.operation_windows.get(operation).copied().flatten())
    }

    /// The window what `origin` reported shows in, and a prompt opens over: that main
    /// window while it is open, else the active browsing window; None while there is none.
    pub(crate) fn report_window(&self, origin: Option<WindowId>) -> Option<AnyWindowHandle> {
        origin
            .and_then(|origin| {
                self.main_windows
                    .iter()
                    .find(|main| main.handle.window_id() == origin)
            })
            .map(MainWindow::handle)
            .or_else(|| self.active_browsing_window())
    }

    /// The workspace of `window`, wherever its fields are.
    pub(crate) fn window_state(&self, window: WindowId) -> Option<&WorkspaceState> {
        if self.current_window == Some(window) {
            return Some(&self.state);
        }
        self.main_windows
            .iter()
            .find(|main| main.handle.window_id() == window)?
            .parked
            .as_ref()
            .map(WindowFields::state)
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

    /// Records `window` as a main window, showing `fields`; without them, it takes the
    /// fields of no window (`windowless`), the session's.
    pub(crate) fn add_main_window(
        &mut self,
        window: AnyWindowHandle,
        fields: Option<WindowFields>,
        chooser: bool,
        cx: &mut gpui::App,
    ) {
        let fields = match fields {
            Some(fields) => Some(fields),
            None if self.enter_windowless() => None,
            None => {
                log::warn!("No fields left for a new main window: it opens on a new tab");
                Some(WindowFields::new(
                    WorkspaceState::new(),
                    self.sidebar_width,
                    false,
                    None,
                    cx,
                ))
            }
        };
        if !chooser {
            self.forget_windows_closed_together();
        }
        let taken = fields.is_none();
        let asked_by = fields
            .as_ref()
            .and_then(|fields| fields.chooser.as_ref())
            .and_then(|mode| mode.asked_by());
        self.main_windows.push(MainWindow {
            handle: window,
            parked: fields,
            subscriptions: Vec::new(),
            activated: next_activation(),
            seen: true,
            chooser,
            asked_by,
        });
        if taken {
            self.current_window = Some(window.window_id());
        }
        self.last_active_window = Some(window.window_id());
        self.enter_window(window.window_id());
    }

    /// Puts the fields of no window on `OxydeApp`, the current window's parked: false
    /// when there are none, a browsing window showing the session.
    pub(crate) fn enter_windowless(&mut self) -> bool {
        let Some(current) = self.current_window else {
            return true;
        };
        let Some(mut fields) = self.windowless.take() else {
            return false;
        };
        fields.swap(self);
        if let Some(main) = self
            .main_windows
            .iter_mut()
            .find(|main| main.handle.window_id() == current)
        {
            main.parked = Some(fields);
        }
        self.current_window = None;
        true
    }

    /// Puts on `OxydeApp` the fields of the browsing window activated last, else those
    /// of no window: where folders handed over by another launch go, never into a file
    /// chooser's window.
    pub(crate) fn enter_browsing(&mut self) {
        match self.active_browsing_window() {
            Some(window) => {
                self.enter_window(window.window_id());
            }
            None => {
                self.enter_windowless();
            }
        }
    }

    /// The fields a browsing window opened now would show: those of no window.
    pub(crate) fn windowless_placement(&self) -> Option<WindowPlacement> {
        match (&self.windowless, self.current_window) {
            (Some(fields), _) => fields.window_placement,
            (None, None) => self.window_placement,
            (None, Some(_)) => None,
        }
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

    /// Forgets a closed main window and returns its fields, unless it is the last
    /// browsing one: Oxyde then keeps them as those of no window, which a main window
    /// opened later shows again. A file chooser's fields go with it.
    pub(crate) fn forget_main_window(&mut self, window: WindowId) -> Option<WindowFields> {
        let index = self
            .main_windows
            .iter()
            .position(|main| main.handle.window_id() == window)?;
        let chooser = self.main_windows[index].chooser;
        // An administrator waiting for a name typed there goes with it, whatever is kept.
        match &mut self.main_windows[index].parked {
            Some(fields) => fields.created_as_administrator = None,
            None => self.keep_administrator_for(None),
        }
        if self.current_window == Some(window) {
            // Another window takes over, a browsing one first; alone, a chooser gives
            // way to the fields of no window.
            let other = self
                .main_windows
                .iter()
                .filter(|main| main.handle.window_id() != window)
                .min_by_key(|main| main.chooser)
                .map(|main| main.handle.window_id());
            match other {
                Some(other) => {
                    self.enter_window(other);
                }
                None => {
                    self.enter_windowless();
                }
            }
        }
        let removed = self.main_windows.remove(index);
        self.refresh_presence();
        if self.current_window == Some(window) {
            // The last window, a browsing one: its fields stay on `OxydeApp`.
            self.current_window = None;
        }
        if self.last_active_window == Some(window) {
            self.last_active_window = self
                .main_windows
                .iter()
                .max_by_key(|main| main.activated)
                .map(|main| main.handle.window_id());
        }
        if chooser {
            return None;
        }
        if self.browsing_window_count() == 0 {
            if let Some(fields) = removed.parked {
                self.windowless = Some(fields);
            }
            return None;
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

    /// The docked Viewer's tab of the other window activated last that has one.
    pub(crate) fn last_viewer_tab(&self) -> Option<String> {
        self.main_windows
            .iter()
            .filter_map(|main| {
                let tab = main.parked.as_ref()?.state().viewer_tab_id()?;
                Some((main.activated, tab))
            })
            .max_by_key(|(activated, _)| *activated)
            .map(|(_, tab)| tab)
    }

    /// The main windows, the one activated or raised last first: front to back, as far
    /// as Oxyde knows.
    pub(crate) fn main_windows_front_to_back(&self) -> Vec<AnyWindowHandle> {
        let mut windows: Vec<_> = self.browsing_windows().collect();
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
        // A prompt works with the fields of the window it locks.
        let target = window
            .map(|window| crate::components::backdrop::owner_of(window).unwrap_or(window))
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
        match current {
            Some(current) => self.main_windows[current].parked = Some(fields),
            // The fields of no window wait aside.
            None if self.current_window.is_none() => self.windowless = Some(fields),
            None => {}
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
    pub(crate) fn tab_mut(&mut self, tab_id: &str) -> Option<&mut crate::workspace::TabState> {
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
    /// The session kept while no browsing window shows it is not visited: what changes
    /// tabs alone goes through `workspaces_mut`.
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

    /// Every main window's workspace, the current one first, then that of no window.
    pub(crate) fn workspaces(&self) -> impl Iterator<Item = &WorkspaceState> {
        std::iter::once(&self.state)
            .chain(
                self.main_windows
                    .iter()
                    .filter_map(|main| main.parked.as_ref().map(WindowFields::state)),
            )
            .chain(self.windowless.iter().map(WindowFields::state))
    }

    /// Every main window's workspace, the current one first, then that of no window.
    pub(crate) fn workspaces_mut(&mut self) -> impl Iterator<Item = &mut WorkspaceState> {
        std::iter::once(&mut self.state)
            .chain(
                self.main_windows
                    .iter_mut()
                    .filter_map(|main| main.parked.as_mut().map(WindowFields::state_mut)),
            )
            .chain(self.windowless.iter_mut().map(WindowFields::state_mut))
    }

    /// Rebuilds every window's sidebar rows from the places and its unfolded folders.
    pub(crate) fn refresh_sidebars(&mut self) {
        self.state.refresh_sidebar(&self.places);
        let parked = self
            .main_windows
            .iter_mut()
            .filter_map(|main| main.parked.as_mut())
            .chain(self.windowless.as_mut());
        for fields in parked {
            fields.state_mut().refresh_sidebar(&self.places);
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

#[cfg(test)]
#[path = "main_windows/tests/prompts.rs"]
mod tests;
