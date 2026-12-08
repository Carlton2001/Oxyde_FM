//! Tabs moving from one main window to another, or to a window of their own.

use super::super::OxydeApp;
use crate::ui::workspace::WorkspaceState;
use gpui::{point, px, AnyWindowHandle, Bounds, Context, Pixels, Point, Window, WindowVisibility};
use oxyde_lib::models::config::WindowPlacement;

/// What releasing a dragged tab outside its window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutsideTabDrop {
    /// It joins this main window, under the pointer.
    Join(AnyWindowHandle),
    /// It opens in a new window there.
    NewWindow,
    /// Its window's only tab, it stays.
    Stay,
}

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
        if self.enter_window_of_pane(pane_id) {
            self.open_tab_in_new_window(pane_id, index, None, cx);
        }
    }

    /// Moves the tab `index` of `pane_id`, in the current window, to a new main window
    /// at `placement`, or where it cascades.
    fn open_tab_in_new_window(
        &mut self,
        pane_id: &str,
        index: usize,
        placement: Option<WindowPlacement>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.state.detach_tab(pane_id, index) else {
            return;
        };
        let state = WorkspaceState::with_tab(tab);
        self.save_workspace(cx);
        cx.notify();
        let app = cx.entity();
        // Outside this update: GPUI draws the window before `open_new` returns.
        cx.defer(move |cx| {
            if super::lifecycle::open_new(app.clone(), state, placement, cx).is_some() {
                app.update(cx, |app, cx| app.save_workspace(cx));
            }
        });
    }

    /// Moves the tab `index` of `pane_id`, in another main window, to the end of
    /// `target_pane` in the current one, or of its active pane; returns where it is now.
    /// A window whose only tab leaves shows a stand-in until it closes, after this update.
    fn bring_tab(
        &mut self,
        pane_id: &str,
        index: usize,
        target_pane: &str,
        cx: &mut Context<Self>,
    ) -> Option<(String, usize)> {
        let here = self.current_window?;
        if !self.enter_window_of_pane(pane_id) {
            return None;
        }
        let source = self.current_main_window();
        let alone = !self.state.can_detach_tab(pane_id, index);
        let tab = if alone {
            self.state.take_last_tab(pane_id, index)
        } else {
            self.state.detach_tab(pane_id, index)
        };
        if alone && tab.is_some() {
            self.request_shown_tabs(cx);
        }
        self.enter_window(here);
        let pane = self.state.attach_tab(target_pane, tab?);
        let index = self.state.find_pane(&pane)?.tabs.len().checked_sub(1)?;
        self.dragging_tab = Some((pane.clone(), index));
        if let Some(source) = source.filter(|_| alone) {
            let app = cx.entity();
            cx.defer(move |cx| super::lifecycle::close_emptied(&app, source, cx));
        }
        Some((pane, index))
    }

    /// Where the dragged tab `index` of `pane_id`, dropped on `target_pane` of the current
    /// window, is now. Under Wayland the drop reaches the window under the pointer, so the
    /// tab may come from another main window: it moves to the end of that pane first.
    pub(crate) fn adopt_dropped_tab(
        &mut self,
        pane_id: &str,
        index: usize,
        target_pane: &str,
        cx: &mut Context<Self>,
    ) -> Option<(String, usize)> {
        if self.state.find_pane(pane_id).is_some() {
            return Some((pane_id.to_string(), index));
        }
        self.bring_tab(pane_id, index, target_pane, cx)
    }

    /// A tab dragged from another main window and dropped in this one outside its tab
    /// strips and split zones joins the active pane.
    pub(crate) fn adopt_stray_dragged_tab(&mut self, cx: &mut Context<Self>) {
        let Some((pane_id, index)) = self.dragging_tab.clone() else {
            return;
        };
        if self.state.find_pane(&pane_id).is_some() {
            return;
        }
        let pane = self.state.active_pane_id.clone();
        if self.bring_tab(&pane_id, index, &pane, cx).is_some() {
            self.reconcile_watchers(cx);
            self.save_workspace(cx);
            cx.notify();
        }
    }

    /// The system drag of a tab out of `window` ended with no window taking it (Wayland,
    /// where the window cannot follow the pointer outside): the tab opens in a new window
    /// the compositor places, unless it is its window's only one.
    pub(crate) fn detach_cancelled_tab_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some((pane_id, index)) = self.dragging_tab.clone() else {
            return;
        };
        if self.enter_window(window.window_handle().window_id()) {
            self.open_tab_in_new_window(&pane_id, index, None, cx);
        }
        self.finish_pointer_drag(cx);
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
        match self.outside_tab_drop(position, window, cx) {
            OutsideTabDrop::Join(target) => {
                if self.enter_window(target.window_id()) {
                    let pane = self.state.active_pane_id.clone();
                    self.bring_tab(&pane_id, index, &pane, cx);
                }
                // The rest of this release belongs to the window it happened in.
                self.enter_window(source.window_id());
                self.reconcile_watchers(cx);
                self.save_workspace(cx);
                cx.notify();
                cx.defer(move |cx| {
                    let _ = target.update(cx, |_, window, _| window.activate_window());
                });
            }
            OutsideTabDrop::Stay => {}
            OutsideTabDrop::NewWindow => {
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
                self.open_tab_in_new_window(&pane_id, index, Some(placement), cx);
            }
        }
    }
}

impl OxydeApp {
    /// What releasing the dragged tab at `position`, outside `window`, its main window,
    /// would do: join the main window in front there, or else open in a new one.
    pub(crate) fn outside_tab_drop(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> OutsideTabDrop {
        let screen = window.bounds().origin + position;
        let target = self
            .main_windows_front_to_back(window.window_handle().window_id())
            .into_iter()
            .find(|other| {
                other
                    .update(cx, |_, window, _| {
                        window.visibility() != WindowVisibility::Hidden
                            && window.bounds().contains(&screen)
                    })
                    .unwrap_or(false)
            });
        match (target, &self.dragging_tab) {
            (Some(target), _) => OutsideTabDrop::Join(target),
            (None, Some((pane_id, index))) if self.state.can_detach_tab(pane_id, *index) => {
                OutsideTabDrop::NewWindow
            }
            (None, _) => OutsideTabDrop::Stay,
        }
    }

    /// The pointer dragging a tab is at `position`, outside `window`: no zone of this
    /// window takes it any more, and its slot in the strip closes.
    pub(crate) fn leave_tab_drop_zones(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging_tab.is_none()
            || Bounds::new(Point::default(), window.viewport_size()).contains(&position)
        {
            return;
        }
        if self.highlight_split_pane.is_some()
            || self.drop_target_pane.is_some()
            || self.drop_target_idx.is_some()
        {
            self.highlight_split_pane = None;
            self.drop_target_pane = None;
            self.drop_target_idx = None;
            cx.notify();
        }
    }
}
