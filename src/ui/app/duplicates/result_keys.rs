//! The results as one list from the keyboard: a single Tab stop whose cursor the
//! arrows, Home, End and the pages move, outlined while the keyboard holds the list.
//! Enter or Space folds a group or shows a file in the main window; Left folds a
//! group, or goes from a file to its group, and Right unfolds it.
use super::{presentation::Row, DuplicateWindow};
use gpui::*;

/// Rows Page Up and Page Down move.
const PAGE: usize = 10;

impl DuplicateWindow {
    /// Folds or unfolds group `index`.
    pub(super) fn toggle_group(&mut self, index: usize, cx: &mut Context<Self>) {
        let collapsed = std::sync::Arc::make_mut(&mut self.collapsed);
        if !collapsed.remove(&index) {
            collapsed.insert(index);
        }
        self.prepare_results(false, cx);
        cx.notify();
    }

    /// Selects `path` in the main window's active pane, showing its folder.
    pub(super) fn reveal_result(&mut self, path: String, cx: &mut Context<Self>) {
        self.tooltip_task = None;
        self.hovered_result = None;
        self.result_tooltip = None;
        cx.notify();
        let _ = self.owner.update(cx, |owner, cx| {
            let pane = owner.state.active_pane_id.clone();
            owner.reveal_item(&pane, path, cx);
        });
    }

    /// The row the keyboard outlines, while it holds the list.
    pub(super) fn keyboard_row(&self, window: &Window) -> Option<usize> {
        (self.results_focus.is_focused(window) && window.last_input_was_keyboard())
            .then(|| {
                self.result_cursor
                    .min(self.result_rows.len.saturating_sub(1))
            })
            .filter(|_| self.result_rows.len > 0)
    }

    /// A key on the focused list; true when it took it.
    pub(super) fn result_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let len = self.result_rows.len;
        if len == 0 || keystroke.modifiers.modified() {
            return false;
        }
        let current = self.result_cursor.min(len - 1);
        let row = self.result_rows.row(current);
        let target = match keystroke.key.as_str() {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(len - 1),
            "home" => 0,
            "end" => len - 1,
            "pageup" => current.saturating_sub(PAGE),
            "pagedown" => (current + PAGE).min(len - 1),
            "enter" | "space" => {
                match row {
                    Some(Row::Header { group, .. }) => self.toggle_group(group, cx),
                    Some(Row::File { group, file }) => {
                        if let Some(path) = self
                            .groups
                            .get(group)
                            .and_then(|group| group.files.get(file))
                            .map(|file| file.path.clone())
                        {
                            self.reveal_result(path, cx);
                        }
                    }
                    None => {}
                }
                return true;
            }
            "left" => match row {
                Some(Row::Header {
                    group,
                    expanded: true,
                    ..
                }) => {
                    self.toggle_group(group, cx);
                    return true;
                }
                // From a file, its group's header, the nearest header above it.
                Some(Row::File { .. }) => (0..current)
                    .rev()
                    .find(|index| matches!(self.result_rows.row(*index), Some(Row::Header { .. })))
                    .unwrap_or(current),
                _ => current,
            },
            "right" => {
                if let Some(Row::Header {
                    group,
                    expanded: false,
                    ..
                }) = row
                {
                    self.toggle_group(group, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.result_cursor = target;
        self.result_list
            .scroll_to_item(target, ScrollStrategy::Nearest);
        cx.notify();
        true
    }
}
