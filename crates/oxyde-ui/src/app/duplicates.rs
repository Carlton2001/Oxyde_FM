//! The window that asks where to look for duplicates and what makes two files the same.
//! The main window lists what is found (`duplicate_tab`).
mod criteria;
mod lifecycle;
mod location_keys;
mod locations;
mod scroll;
mod sources;
mod window;

pub(crate) use lifecycle::close_duplicate_windows;

use super::OxydeApp;
use gpui::{FocusHandle, ScrollHandle, Subscription, Task, WeakEntity};

pub struct DuplicateWindow {
    owner: WeakEntity<OxydeApp>,
    locations: locations::Locations,
    /// What was last checked for the active pane.
    followed: Vec<String>,
    /// The locations' one Tab stop, and the entry its arrows reached.
    locations_focus: FocusHandle,
    location_cursor: usize,
    /// The entry outlined at the last render, to scroll a newly reached one into view.
    shown_location: std::cell::Cell<Option<usize>>,
    criteria: criteria::Criteria,
    /// Keyboard stops of the criteria checkboxes.
    option_focus: [FocusHandle; criteria::COUNT],
    /// The footer's Close, then Search.
    footer_focus: [FocusHandle; 2],
    sources_scroll: ScrollHandle,
    scrollbar_origins: std::collections::HashMap<String, gpui::Point<f32>>,
    grab_offset: f32,
    scroll_drag: Option<(String, f32, f32, ScrollHandle)>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    resize_task: Option<Task<()>>,
}
