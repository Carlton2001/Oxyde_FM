//! A tab dragged out of its main window, over the others. Under Windows and X11 the
//! window it left keeps the pointer: it passes each move and the release on to the main
//! window under the pointer, whose tab strips and split zones then take the tab as
//! their own window's tabs (`adopt_dropped_tab`). Under Wayland the compositor does it.

use super::super::OxydeApp;
use gpui::{AnyWindowHandle, Bounds, Context, Pixels, Point, Window, WindowVisibility};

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
    /// Whether the tab being dragged belongs to the current window, which then follows
    /// the pointer for it.
    pub(crate) fn drags_own_tab(&self) -> bool {
        self.dragging_tab
            .as_ref()
            .is_some_and(|(pane, _)| self.state.find_pane(pane).is_some())
    }

    /// Whether the tab `index` of `source`, dragged from this window or another, may
    /// join `target` here: no Viewer leaves its pane or enters one holding a Viewer.
    pub(crate) fn can_take_dragged_tab(&self, source: &str, index: usize, target: &str) -> bool {
        if self.state.find_pane(source).is_some() {
            return self.state.can_merge_tab(source, index, target);
        }
        let Some(tab) = self
            .workspaces()
            .find_map(|workspace| workspace.find_pane(source)?.tabs.get(index))
        else {
            return false;
        };
        self.state
            .find_pane(target)
            .is_some_and(|pane| !tab.is_viewer() && !pane.tabs.iter().any(|tab| tab.is_viewer()))
    }

    /// The main window in front under `position`, outside `window`, with that position in
    /// it.
    fn main_window_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyWindowHandle, Point<Pixels>)> {
        let screen = window.bounds().origin + position;
        self.main_windows_front_to_back(window.window_handle().window_id())
            .into_iter()
            .find_map(|other| {
                other
                    .update(cx, |_, window, _| {
                        let bounds = window.bounds();
                        (window.visibility() != WindowVisibility::Hidden
                            && bounds.contains(&screen))
                        .then(|| (other, screen - bounds.origin))
                    })
                    .ok()
                    .flatten()
            })
    }

    /// What releasing the dragged tab at `position`, outside `window`, its main window,
    /// would do: join the main window in front there, or else open in a new one.
    pub(crate) fn outside_tab_drop(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> OutsideTabDrop {
        match (
            self.main_window_at(position, window, cx),
            &self.dragging_tab,
        ) {
            (Some((target, _)), _) => OutsideTabDrop::Join(target),
            (None, Some((pane_id, index))) if self.state.can_detach_tab(pane_id, *index) => {
                OutsideTabDrop::NewWindow
            }
            (None, _) => OutsideTabDrop::Stay,
        }
    }

    /// The pointer dragging a tab of `window` is at `position`. The zones of the windows
    /// it is no longer over give the tab up: the strip it left closes its slot. Returns
    /// the main window it is over outside `window`, with the position there, to pass the
    /// pointer on to.
    pub(crate) fn track_tab_drag(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyWindowHandle, Point<Pixels>)> {
        if !self.drags_own_tab() {
            return None;
        }
        let inside = Bounds::new(Point::default(), window.viewport_size()).contains(&position);
        let over = if inside {
            None
        } else {
            self.main_window_at(position, window, cx)
        };
        let left_other = self.tab_drag_over != over.map(|(other, _)| other);
        self.tab_drag_over = over.map(|(other, _)| other);
        // Inside, other windows' zones are stale; outside, this window's, and the zones
        // of a window the pointer just left.
        let stale = |this: &Self, pane: &str| {
            let own = this.state.find_pane(pane).is_some();
            if inside {
                !own
            } else {
                own || left_other
            }
        };
        let mut changed = false;
        if self
            .drop_target_pane
            .as_deref()
            .is_some_and(|pane| stale(self, pane))
        {
            self.drop_target_pane = None;
            self.drop_target_idx = None;
            changed = true;
        }
        if self
            .highlight_split_pane
            .as_deref()
            .is_some_and(|pane| stale(self, pane))
        {
            self.highlight_split_pane = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
        over
    }
}
