mod calendar;
mod render;
mod settings;
mod validation;
mod window;

pub use validation::parse_advanced_path;
pub(crate) use window::close_advanced_search_windows;

use super::{ContextMenuInstance, OxydeApp};
use crate::components::input::TextInput;
use gpui::*;

/// What the window was opened with.
struct Opened {
    /// The location of the tab it was asked from.
    tab: String,
    values: Vec<String>,
    flags: [bool; 6],
    unit: usize,
}

impl Opened {
    /// Whether the window no longer answers a request from `tab` and can be replaced: it
    /// was opened from another location, and nothing was typed or chosen in it since.
    fn outdated(&self, tab: &str, values: &[String], flags: [bool; 6], unit: usize) -> bool {
        self.tab != tab && self.values == values && self.flags == flags && self.unit == unit
    }
}

pub struct AdvancedSearchDialog {
    opened: Opened,
    inputs: Vec<Entity<TextInput>>,
    values: Vec<String>,
    flags: [bool; 6], // name regex, content regex, recursive, archives, case, accents
    unit: usize,
    error: bool,
    focus: FocusHandle,
    pane: String,
    calendar: Option<(usize, chrono::NaiveDate)>,
    /// Keyboard of the date picker in its popup window.
    calendar_focus: FocusHandle,
    /// The two date fields, under which their picker opens.
    calendar_anchors: [Option<Bounds<Pixels>>; 2],
    controls: Vec<FocusHandle>,
    /// The folder being checked, before Enter goes back to the search.
    folder_check: Option<Task<()>>,
    /// Restarts the folder field's shake for each refusal.
    folder_shake: u64,
}

/// The lists opened from a button of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum List {
    Unit,
    /// What the text of a field, by its index, is made of.
    Help(usize),
}

pub struct AdvancedSearchWindow {
    owner: WeakEntity<OxydeApp>,
    advanced_search: Option<AdvancedSearchDialog>,
    context_menus: Vec<ContextMenuInstance>,
    /// The list a button opened, with its scroll state, so a second click on it closes it.
    list: Option<(List, UniformListScrollHandle)>,
    /// When an outside click dismissed a list, before its button sees the click.
    list_dismissed: Option<(List, std::time::Instant)>,
    /// When the date picker of a field last closed, before its button sees the press.
    calendar_dismissed: Option<(usize, std::time::Instant)>,
    /// Day of the month the picker returns to after a shorter month (31 after February).
    calendar_day: u32,
    /// The buttons opening a list, which opens under them.
    list_anchors: std::collections::HashMap<List, Bounds<Pixels>>,
    handle: WeakEntity<Self>,
    scrollbar_origins: std::collections::HashMap<String, Point<f32>>,
    grab_offset: f32,
    _subscriptions: Vec<Subscription>,
}

impl crate::components::scrollbar::ScrollbarState for AdvancedSearchWindow {
    fn scrollbar_origins(&mut self) -> &mut std::collections::HashMap<String, Point<f32>> {
        &mut self.scrollbar_origins
    }
    fn set_grab_offset(&mut self, offset: f32) {
        self.grab_offset = offset;
    }
}

#[cfg(test)]
#[path = "advanced_search/tests/window.rs"]
mod window_tests;
