//! Tabs moving from one main window to another, or to a window of their own.

use super::super::OxydeApp;
use crate::ui::workspace::WorkspaceState;
use gpui::Context;

impl OxydeApp {
    /// Whether the tab `index` of `pane_id` may leave for a window of its own: the
    /// current window keeps another location.
    pub(crate) fn can_move_tab_to_new_window(&self, pane_id: &str, index: usize) -> bool {
        self.state.can_detach_tab(pane_id, index)
    }

    /// Moves the tab `index` of `pane_id` to a new main window, below and right of this one.
    pub(crate) fn move_tab_to_new_window(
        &mut self,
        pane_id: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_pane(pane_id);
        let Some(tab) = self.state.detach_tab(pane_id, index) else {
            return;
        };
        let state = WorkspaceState::with_tab(tab);
        self.save_workspace(cx);
        cx.notify();
        let app = cx.entity();
        // Outside this update: GPUI draws the window before `open_new` returns.
        cx.defer(move |cx| {
            if super::lifecycle::open_new(app.clone(), state, cx).is_some() {
                app.update(cx, |app, cx| app.save_workspace(cx));
            }
        });
    }
}
