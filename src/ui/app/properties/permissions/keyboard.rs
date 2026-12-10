//! The Permissions tab from the keyboard: every control is a Tab stop in reading
//! order. The arrows choose among a row's levels or the files/folders switch, Up and
//! Down change the owner or group as a closed list does, Space or Enter opens that
//! list, and Space flips a switch (GPUI clicks a focused element on it). The ring shows only when the keyboard brought the
//! focus.
use super::{PermissionMenu, PermissionsEdit};
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// A control of the tab that takes the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(in crate::ui::app::properties) enum Stop {
    /// Levels as segments, or the owner's and group's lists.
    Menu(PermissionMenu),
    /// Files or folders, for the item's levels or the content's.
    Kind {
        enclosed: bool,
    },
    /// Switches, which Space clicks.
    Executable,
    EnclosedApply,
}

/// The stops' focus handles, kept across frames, and those the last frame drew.
#[derive(Default)]
pub(in crate::ui::app::properties) struct Stops {
    handles: RefCell<HashMap<Stop, FocusHandle>>,
    shown: RefCell<Vec<Stop>>,
}

impl Stops {
    /// At the start of a frame: the stops drawn next make the Tab order.
    pub(super) fn begin(&self) {
        self.shown.borrow_mut().clear();
    }

    /// The handle of `stop`, which this frame draws.
    pub(super) fn track(&self, stop: Stop, cx: &mut App) -> FocusHandle {
        self.shown.borrow_mut().push(stop);
        self.handles
            .borrow_mut()
            .entry(stop)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    pub(in crate::ui::app::properties) fn order(&self) -> Vec<FocusHandle> {
        let handles = self.handles.borrow();
        self.shown
            .borrow()
            .iter()
            .filter_map(|stop| handles.get(stop).cloned())
            .collect()
    }

    fn focused(&self, window: &Window) -> Option<Stop> {
        let handles = self.handles.borrow();
        self.shown
            .borrow()
            .iter()
            .copied()
            .find(|stop| handles.get(stop).is_some_and(|h| h.is_focused(window)))
    }
}

impl PermissionsEdit {
    /// A key on the focused control; true when the tab took it.
    pub(in crate::ui::app::properties) fn key(
        &mut self,
        keystroke: &Keystroke,
        window: &Window,
        cx: &App,
    ) -> bool {
        let Some(stop) = self.stops.focused(window) else {
            return false;
        };
        let key = keystroke.key.as_str();
        if keystroke.modifiers.modified() && !(key == "down" && keystroke.modifiers.alt) {
            return false;
        }
        match stop {
            Stop::Menu(menu @ (PermissionMenu::Owner | PermissionMenu::Group)) => match key {
                "up" | "down" if !keystroke.modifiers.alt => self.step(menu, key == "down", cx),
                "space" | "enter" | "down" => {
                    self.menu = (self.menu != Some(menu)).then_some(menu);
                    true
                }
                _ => false,
            },
            Stop::Menu(menu) => match key {
                "left" | "right" => self.step(menu, key == "right", cx),
                _ => false,
            },
            Stop::Kind { enclosed } => match key {
                "left" | "right" | "space" => {
                    let shown = if enclosed {
                        &mut self.enclosed_folders_shown
                    } else {
                        &mut self.folders_shown
                    };
                    *shown = key == "right" || (key == "space" && !*shown);
                    true
                }
                _ => false,
            },
            // A switch's row takes Space as a click, as GPUI gives it to a focused
            // element that has one.
            _ => false,
        }
    }

    /// Picks the entry after or before the chosen one, stopping at the ends.
    fn step(&mut self, menu: PermissionMenu, forward: bool, cx: &App) -> bool {
        let entries = self.entries(menu, cx);
        let current = entries.iter().position(|(_, selected, _)| *selected);
        let target = match (current, forward) {
            (None, _) => Some(0),
            (Some(index), true) => (index + 1 < entries.len()).then_some(index + 1),
            (Some(index), false) => index.checked_sub(1),
        };
        let open = self.menu;
        if let Some(pick) = target.and_then(|index| entries.get(index).map(|(_, _, pick)| *pick)) {
            self.pick(menu, pick);
            // A list opened from the keyboard stays open while the arrows go through it.
            self.menu = open;
        }
        true
    }
}
