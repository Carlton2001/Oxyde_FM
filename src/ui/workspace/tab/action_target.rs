//! The one entry an action on a single item targets within a selection.
use crate::ui::date_groups::DisplayRow;
use crate::ui::workspace::TabState;
use std::sync::Arc;

#[cfg(test)]
#[path = "action_target/tests/target.rs"]
mod target_tests;

impl TabState {
    /// What Rename, F2 and the keyboard menu act on, and what the list outlines: the
    /// keyboard cursor when it is selected, else the first selected entry `rows` show,
    /// else the first selected entry the filters keep (members of collapsed groups).
    pub(crate) fn action_target(&self, rows: &[DisplayRow]) -> Option<String> {
        self.selected_cursor()
            .cloned()
            .or_else(|| self.first_selected(rows))
    }

    /// [`Self::action_target`] for the rows a list draws, kept while neither the
    /// selection nor these rows change: a large selection is not scanned at each frame.
    pub(crate) fn displayed_action_target(&self, rows: &Arc<Vec<DisplayRow>>) -> Option<String> {
        if let Some(cursor) = self.selected_cursor() {
            return Some(cursor.clone());
        }
        let snapshot = self.selection_snapshot();
        let mut cache = snapshot.first_displayed.borrow_mut();
        if let Some((cached_rows, target)) = cache.as_ref() {
            if Arc::ptr_eq(cached_rows, rows) {
                return target.clone();
            }
        }
        let target = self.first_selected(rows);
        *cache = Some((rows.clone(), target.clone()));
        target
    }

    /// The entry the list outlines: the cursor Ctrl and the arrows moved, selected or
    /// not, else [`Self::displayed_action_target`].
    pub(crate) fn displayed_outline(&self, rows: &Arc<Vec<DisplayRow>>) -> Option<String> {
        if self.cursor_detached {
            return self.keyboard_cursor.clone();
        }
        self.displayed_action_target(rows)
    }

    fn selected_cursor(&self) -> Option<&String> {
        self.keyboard_cursor
            .as_ref()
            .filter(|cursor| self.selected_paths.contains(*cursor))
    }

    fn first_selected(&self, rows: &[DisplayRow]) -> Option<String> {
        if self.selected_paths.is_empty() {
            return None;
        }
        let files = self.filtered_files();
        rows.iter()
            .find_map(|row| match row {
                DisplayRow::Files(indices) => indices
                    .iter()
                    .filter_map(|index| files.get(*index))
                    .find(|file| self.selected_paths.contains(&file.path))
                    .map(|file| file.path.clone()),
                _ => None,
            })
            .or_else(|| self.selection_snapshot().shown.first().cloned())
    }
}
