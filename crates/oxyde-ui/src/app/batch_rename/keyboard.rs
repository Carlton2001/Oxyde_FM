//! The list's keyboard, as the main window's lists: the arrows move and Shift extends,
//! Space checks, F2 corrects, Alt+↑ and Alt+↓ move rows.
use super::BatchRenameWindow;
use gpui::*;

impl BatchRenameWindow {
    /// Rows a page holds, less one that stays in sight.
    fn page(&self) -> usize {
        let height = self.list_scroll.0.borrow().base_handle.bounds().size.height;
        let row = crate::scale::rem_pixels(super::table::ROW);
        ((height / row) as usize).saturating_sub(1).max(1)
    }

    /// Returns whether the key was taken.
    pub(super) fn list_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The keys typed in a correction are the field's.
        if self.editing.is_some() || self.visible.is_empty() {
            return false;
        }
        let modifiers = key.modifiers;
        let last = self.visible.len() - 1;
        let place = self
            .cursor
            .and_then(|row| self.visible.iter().position(|shown| *shown == row));
        let from = place.unwrap_or(0);
        if modifiers.alt && matches!(key.key.as_str(), "up" | "down") {
            self.move_by_key(key.key == "up", cx);
            return true;
        }
        let target = match key.key.as_str() {
            "down" if place.is_none() => Some(0),
            "up" => Some(from.saturating_sub(1)),
            "down" => Some((from + 1).min(last)),
            "home" => Some(0),
            "end" => Some(last),
            "pageup" => Some(from.saturating_sub(self.page())),
            "pagedown" => Some((from + self.page()).min(last)),
            _ => None,
        };
        if let Some(place) = target {
            let row = self.visible[place];
            if modifiers.shift {
                self.select_to(row, cx);
            } else if modifiers.control {
                self.point_at(row, cx);
            } else {
                self.move_cursor(row, cx);
            }
            self.reveal(row);
            return true;
        }
        match (key.key.as_str(), modifiers.control) {
            ("c", true) => self.copy_names(cx),
            ("v", true) => self.paste_names(cx),
            ("a", true) => {
                self.selected = self.visible.iter().copied().collect();
                cx.notify();
            }
            ("space", true) => {
                let Some(row) = self.cursor else {
                    return true;
                };
                if !self.selected.remove(&row) {
                    self.selected.insert(row);
                }
                cx.notify();
            }
            ("space", false) => {
                if let Some(row) = self.cursor {
                    let included = self.is_included(row);
                    let rows = self.targets(row);
                    self.include(&rows, !included, cx);
                }
            }
            ("f2" | "enter", false) => {
                if let Some(row) = self.cursor {
                    self.edit_name(row, window, cx);
                }
            }
            ("delete", false) => {
                if let Some(row) = self.cursor {
                    let rows = self.targets(row);
                    self.remove(&rows, cx);
                }
            }
            ("menu" | "contextmenu", _) => {
                if let Some(row) = self.cursor {
                    self.reveal(row);
                    self.open_row_menu(row, None, cx);
                }
            }
            ("f10", _) if modifiers.shift => {
                if let Some(row) = self.cursor {
                    self.reveal(row);
                    self.open_row_menu(row, None, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Alt+↑ and Alt+↓: the cursor's rows go past the row shown beside them.
    fn move_by_key(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(cursor) = self.cursor else {
            return;
        };
        let rows = self.targets(cursor);
        // In order, as `targets` gives them: one pass over the rows shown.
        let places = self.visible.iter().enumerate();
        let places = places
            .filter(|(_, shown)| rows.binary_search(shown).is_ok())
            .map(|(place, _)| place);
        let (first, last) = places.fold((usize::MAX, 0), |(first, last), place| {
            (first.min(place), last.max(place))
        });
        let beside = match up {
            true => first.checked_sub(1),
            false => last.checked_add(1),
        };
        if let Some(target) = beside.and_then(|place| self.visible.get(place)) {
            self.move_rows(&rows, *target, cx);
        }
    }
}
