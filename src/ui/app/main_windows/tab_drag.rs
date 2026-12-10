//! A tab dragged out of its main window, over the others. Under Windows and X11 the
//! window it left keeps the pointer: it passes each move and the release on to the main
//! window under the pointer, whose tab strips and split zones then take the tab as
//! their own window's tabs (`adopt_dropped_tab`). Under Wayland the compositor does it.
//! On Windows the main window the pointer enters comes to the front, the one the tab
//! left included, to show all its zones; it is not activated, so the drag goes on.

use super::super::OxydeApp;
use gpui::{AnyWindowHandle, Bounds, Context, Pixels, Point, Window, WindowVisibility};
#[cfg(target_os = "windows")]
use oxyde_lib::platform::platform;
#[cfg(target_os = "windows")]
use raw_window_handle::HasWindowHandle;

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
    /// join `target` here: no tool leaves its pane or enters one holding a tool.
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
            .is_some_and(|pane| !tab.is_tool() && !pane.tabs.iter().any(|tab| tab.is_tool()))
    }

    /// The main window in front under `position`, `window` included, with that position
    /// in it.
    fn main_window_under(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyWindowHandle, Point<Pixels>)> {
        let own = window.window_handle();
        let screen = window.bounds().origin + position;
        self.main_windows_front_to_back()
            .into_iter()
            .find_map(|other| {
                if other == own {
                    return Bounds::new(Point::default(), window.viewport_size())
                        .contains(&position)
                        .then_some((own, position));
                }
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

    /// The main window in front under `position` other than `window`, outside it or over
    /// it, with that position in it.
    fn main_window_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyWindowHandle, Point<Pixels>)> {
        self.main_window_under(position, window, cx)
            .filter(|(other, _)| *other != window.window_handle())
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
    /// the main window it is over other than `window`, outside it or in front of it, with
    /// the position there, to pass the pointer on to.
    pub(crate) fn track_tab_drag(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyWindowHandle, Point<Pixels>)> {
        if !self.drags_own_tab() {
            return None;
        }
        let own = window.window_handle();
        let under = self.main_window_under(position, window, cx);
        let inside = under.is_some_and(|(handle, _)| handle == own);
        let over = under.filter(|(handle, _)| *handle != own);
        let left_other = self.tab_drag_over != over.map(|(other, _)| other);
        self.tab_drag_over = over.map(|(other, _)| other);
        #[cfg(target_os = "windows")]
        if let Some((entered, _)) = under.filter(|_| left_other) {
            self.raise_main_window(entered, cx);
        }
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

    /// The dragged tab left this window through the system (Wayland): the zones it opened
    /// here give it up, as they do when the pointer leaves a window under X11.
    pub(crate) fn tab_drag_left_window(&mut self, cx: &mut Context<Self>) {
        if self.dragging_tab.is_none() {
            return;
        }
        let here = |this: &Self, pane: Option<&str>| {
            pane.is_some_and(|pane| this.state.find_pane(pane).is_some())
        };
        let mut changed = false;
        if here(self, self.drop_target_pane.as_deref()) {
            self.drop_target_pane = None;
            self.drop_target_idx = None;
            changed = true;
        }
        if here(self, self.highlight_split_pane.as_deref()) {
            self.highlight_split_pane = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Brings `target` to the front without activating it, unless it already is.
    #[cfg(target_os = "windows")]
    fn raise_main_window(&mut self, target: AnyWindowHandle, cx: &mut Context<Self>) {
        if !self.main_window_raised(target.window_id()) {
            return;
        }
        // Raising the window enters GPUI: not while one is being updated.
        cx.defer(move |cx| {
            let raw = target
                .update(cx, |_, window, _| {
                    HasWindowHandle::window_handle(window).map(|raw| raw.as_raw())
                })
                .ok()
                .and_then(Result::ok);
            if let Some(Err(error)) = raw.map(|raw| platform().raise_window(raw)) {
                log::warn!("Cannot raise the main window under a dragged tab: {error}");
            }
        });
    }
}
