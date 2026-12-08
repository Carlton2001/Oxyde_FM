//! Tabs moving from one main window to another, or to a window of their own.

use super::super::OxydeApp;
use crate::ui::workspace::WorkspaceState;
use gpui::{point, px, Context, Pixels, Point, Window, WindowVisibility};
use oxyde_lib::models::config::WindowPlacement;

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
            if super::lifecycle::open_new(app.clone(), state, None, cx).is_some() {
                app.update(cx, |app, cx| app.save_workspace(cx));
            }
        });
    }
}

impl OxydeApp {
    /// The tab being dragged was released at `position`, outside `window`, its main
    /// window: it joins the main window there, or else opens in a new one under the
    /// pointer. A window whose only tab joins another closes; alone in the open, it stays.
    pub(crate) fn drop_dragged_tab_outside(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((pane_id, index)) = self.dragging_tab.clone() else {
            return;
        };
        let source = window.window_handle();
        if !self.enter_window(source.window_id()) {
            return;
        }
        let screen = window.bounds().origin + position;
        let target = self
            .main_windows_front_to_back(source.window_id())
            .into_iter()
            .find(|other| {
                other
                    .update(cx, |_, window, _| {
                        window.visibility() != WindowVisibility::Hidden
                            && window.bounds().contains(&screen)
                    })
                    .unwrap_or(false)
            });
        let alone = !self.state.can_detach_tab(&pane_id, index);
        let app = cx.entity();
        match target {
            Some(target) => {
                let tab = if alone {
                    self.state.take_last_tab(&pane_id, index)
                } else {
                    self.state.detach_tab(&pane_id, index)
                };
                let Some(tab) = tab else {
                    return;
                };
                if alone {
                    // Shown until the window closes, or if a prompt keeps it open.
                    self.request_shown_tabs(cx);
                }
                if self.enter_window(target.window_id()) {
                    let pane = self.state.active_pane_id.clone();
                    self.state.attach_tab(&pane, tab);
                }
                // The rest of this release belongs to the window it happened in.
                self.enter_window(source.window_id());
                self.reconcile_watchers(cx);
                self.save_workspace(cx);
                cx.notify();
                cx.defer(move |cx| {
                    if alone {
                        super::lifecycle::close_emptied(&app, source, cx);
                    }
                    let _ = target.update(cx, |_, window, _| window.activate_window());
                });
            }
            None if alone => {}
            None => {
                let Some(tab) = self.state.detach_tab(&pane_id, index) else {
                    return;
                };
                // The pointer holds the tab where it was: over the new window's tab strip.
                let size = window.window_bounds().get_bounds().size;
                let grip = point(
                    px(self.sidebar_width) + px(crate::ui::scale::logical(80.0)),
                    px(crate::ui::scale::logical(56.0)),
                );
                let placement = WindowPlacement {
                    x: (screen.x - grip.x).as_f32(),
                    y: (screen.y - grip.y).as_f32(),
                    width: size.width.as_f32(),
                    height: size.height.as_f32(),
                    maximized: false,
                };
                let state = WorkspaceState::with_tab(tab);
                self.save_workspace(cx);
                cx.notify();
                cx.defer(move |cx| {
                    if super::lifecycle::open_new(app.clone(), state, Some(placement), cx).is_some()
                    {
                        app.update(cx, |app, cx| app.save_workspace(cx));
                    }
                });
            }
        }
    }
}
