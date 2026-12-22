mod lifecycle;
mod location_keys;
mod locations;
mod presentation;
mod result_keys;
mod results;
mod scroll;
mod search;
mod sources;
mod sources_edge;
mod title_actions;
mod window;

pub(crate) use lifecycle::close_duplicate_windows;

use super::OxydeApp;
use crate::ui::components::input::TextInput;
use gpui::{
    AnyView, Entity, FocusHandle, ScrollHandle, Subscription, Task, UniformListScrollHandle,
    WeakEntity,
};
use oxyde_search::commands::duplicates::{
    cancel_find_duplicates, DuplicateGroup, DuplicateSearchState,
};
use std::{collections::HashSet, sync::Arc};

pub struct DuplicateWindow {
    owner: WeakEntity<OxydeApp>,
    locations: locations::Locations,
    /// The locations' one Tab stop, and the entry its arrows reached.
    locations_focus: FocusHandle,
    location_cursor: usize,
    /// The entry outlined at the last render, to scroll a newly reached one into view.
    shown_location: std::cell::Cell<Option<usize>>,
    options: [bool; 3],
    /// Keyboard stops of the three criteria checkboxes.
    option_focus: [FocusHandle; 3],
    /// The footer's Cancel or Close, then Search.
    footer_focus: [FocusHandle; 2],
    groups: Arc<Vec<DuplicateGroup>>,
    /// Shared with the filtering task: a keystroke does not copy it.
    collapsed: std::sync::Arc<HashSet<usize>>,
    filter: Entity<TextInput>,
    query: String,
    filtered: Vec<usize>,
    result_rows: Arc<presentation::Results>,
    result_revision: u64,
    result_list: UniformListScrollHandle,
    /// The results' one Tab stop, and the row its arrows reached.
    results_focus: FocusHandle,
    result_cursor: usize,
    results_scroll: ScrollHandle,
    sources_scroll: ScrollHandle,
    /// The locations' width in rems, once set by a drag or a double click.
    sources_width: Option<f32>,
    resizing_sources: bool,
    sources_grab: f32,
    /// The window's rem and width at the last frame, for the edge's drag.
    rem_px: f32,
    viewport_width: f32,
    scrollbar_origins: std::collections::HashMap<String, gpui::Point<f32>>,
    grab_offset: f32,
    scroll_drag: Option<(String, f32, f32, ScrollHandle)>,
    running: bool,
    searched: bool,
    error: Option<String>,
    cancellation: Arc<DuplicateSearchState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    resize_task: Option<Task<()>>,
    filter_task: Option<Task<()>>,
    filtering: bool,
    hovered_result: Option<String>,
    result_tooltip: Option<(String, AnyView)>,
    tooltip_task: Option<Task<()>>,
}

impl Drop for DuplicateWindow {
    fn drop(&mut self) {
        cancel_find_duplicates(&self.cancellation);
    }
}
