//! The locations as one list from the keyboard: a single Tab stop whose cursor Up, Down,
//! Home and End move over the drives, the folders and « Add a folder… », Left and Right
//! going from one column to the other, outlined while the keyboard holds the list. Space or Enter checks the location under it, or asks for
//! a folder on « Add a folder… »; Delete removes a folder.
use super::DuplicateWindow;
use gpui::*;

/// An entry of the locations list, in the order shown.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum LocationEntry {
    Location(String),
    Add,
}

/// The entry an arrow, Home or End reaches from `current` among `count` entries, of which
/// the first `drives` are in the left column.
pub(super) fn step(current: usize, count: usize, drives: usize, key: &str) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    Some(match key {
        "up" => current.saturating_sub(1),
        "down" => (current + 1).min(last),
        "home" => 0,
        "end" => last,
        // The other column has an entry about as high, its last one if it is shorter.
        "left" if drives > 0 && current >= drives => (current - drives).min(drives - 1),
        "right" if current < drives => (drives + current).min(last),
        "left" | "right" => current,
        _ => return None,
    })
}

impl DuplicateWindow {
    /// The drives, the folders, then « Add a folder… ».
    pub(super) fn location_entries(&self) -> Vec<LocationEntry> {
        let location = |path: &String| LocationEntry::Location(path.clone());
        self.locations
            .drives()
            .chain(self.locations.folders())
            .map(|l| location(&l.path))
            .chain([LocationEntry::Add])
            .collect()
    }

    /// The entry the keyboard outlines, while it holds the list.
    pub(super) fn keyboard_location(&self, window: &Window) -> Option<usize> {
        (self.locations_focus.is_focused(window) && window.last_input_was_keyboard()).then(|| {
            self.location_cursor
                .min(self.location_entries().len().saturating_sub(1))
        })
    }

    /// A key on the focused list; true when it took it.
    pub(super) fn location_key(
        &mut self,
        keystroke: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        let entries = self.location_entries();
        let key = keystroke.key.as_str();
        let drives = self.locations.drives().count();
        if let Some(target) = step(self.location_cursor, entries.len(), drives, key) {
            self.location_cursor = target;
            cx.notify();
            return true;
        }
        let Some(entry) = entries.get(self.location_cursor.min(entries.len() - 1)) else {
            return false;
        };
        match (key, entry) {
            ("space" | "enter", LocationEntry::Add) => self.choose_folder(window, cx),
            ("space" | "enter", LocationEntry::Location(path)) => self.locations.toggle(path),
            // Drives stay listed: only a folder leaves the list.
            ("delete", LocationEntry::Location(path))
                if self.locations.folders().any(|l| &l.path == path) =>
            {
                self.locations.remove(path)
            }
            ("delete", _) => {}
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
#[path = "tests/location_keys.rs"]
mod tests;
