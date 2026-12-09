//! The file chooser's entries as the main window arranges a folder: its name filter,
//! its sort (`workspace::sort_files`, folders first), its type-to-select, and the
//! choices kept between windows: view, sort, the sidebar's width and the folder the
//! last one ended in. The request decides beside them which files appear: none when
//! choosing folders, else those of the type filter shown, as GTK's filters match them.
use crate::ui::workspace::{SortColumn, SortDirection, ViewMode};
use oxyde_lib::models::FileEntry;
use std::collections::HashSet;

/// Kept in the preferences as `file_chooser_options`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    /// The details unless chosen otherwise, unlike the main window's tabs.
    pub(super) view: ViewMode,
    pub(super) sort: SortColumn,
    pub(super) direction: SortDirection,
    pub(super) folder: Option<String>,
    /// The sidebar's width at the baseline scale, once resized here.
    pub(super) sidebar: Option<f32>,
    /// The last folder chosen in by each application that names itself, latest first.
    pub(super) clients: Vec<(String, String)>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            view: ViewMode::Details,
            sort: Default::default(),
            direction: Default::default(),
            folder: None,
            sidebar: None,
            clients: Vec::new(),
        }
    }
}

/// How many applications' folders are kept.
const CLIENTS: usize = 32;

impl Options {
    pub(super) fn from_value(value: Option<&serde_json::Value>) -> Self {
        let mut options: Self = value
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        // Before the tiles, the view was kept as `grid: bool`.
        if value.is_some_and(|value| {
            value.get("view").is_none() && value.get("grid") == Some(&serde_json::Value::Bool(true))
        }) {
            options.view = ViewMode::Grid;
        }
        options
    }

    pub(super) fn to_value(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self).ok()
    }

    pub(super) fn client_folder(&self, client: &str) -> Option<String> {
        self.clients
            .iter()
            .find(|(known, _)| known == client)
            .map(|(_, folder)| folder.clone())
    }

    pub(super) fn remember_client(&mut self, client: &str, folder: &str) {
        self.clients.retain(|(known, _)| known != client);
        self.clients
            .insert(0, (client.to_owned(), folder.to_owned()));
        self.clients.truncate(CLIENTS);
    }
}

/// The main sidebar's bounds, at the baseline scale.
pub(super) const SIDEBAR_MIN: f32 = 150.0;
const SIDEBAR_MAX: f32 = 600.0;
/// What the pane keeps beside the sidebar: the name's minimum and the metadata columns.
pub(super) const PANE_MIN: f32 = 700.0;

/// The sidebar's width for a drag to `requested`, as the main window bounds it, while
/// the pane keeps its minimum in a window `window` wide; both at the baseline scale.
/// Without the main window's rail, a narrower drag stops at the minimum.
pub(super) fn sidebar_width(requested: f32, window: f32) -> f32 {
    requested
        .min(window - PANE_MIN)
        .clamp(SIDEBAR_MIN, SIDEBAR_MAX)
}

pub(super) use crate::ui::workspace::admission::{names_mime_types, Admission};

/// What the list shows, and what its metadata columns are measured from.
#[derive(Default)]
pub(super) struct Arranged {
    pub(super) shown: Vec<FileEntry>,
    pub(super) folders: usize,
    pub(super) types: HashSet<String>,
    pub(super) sizes: HashSet<(u64, bool, bool)>,
}

/// The entries the request admits whose name holds `filter`, without regard to case,
/// in the main window's order for `sort`. `mime_matches` tells whether a MIME type
/// answers a filter's, as the system's database relates them. The values the columns
/// are measured from depend on `entries` alone: only gathered when `measure`.
pub(super) fn arrange(
    entries: &[FileEntry],
    filter: &str,
    admission: &Admission,
    mime_matches: &dyn Fn(&str, &str) -> bool,
    sort: SortColumn,
    direction: SortDirection,
    measure: bool,
) -> Arranged {
    let filter = filter.to_lowercase();
    let admission = admission.matcher(mime_matches);
    let mut shown: Vec<FileEntry> = entries
        .iter()
        .filter(|entry| admission.admits(entry))
        .filter(|entry| filter.is_empty() || entry.name.to_lowercase().contains(&filter))
        .cloned()
        .collect();
    crate::ui::workspace::sort_files(&mut shown, sort, direction);
    let mut arranged = Arranged {
        folders: shown.iter().filter(|entry| entry.is_dir).count(),
        ..Default::default()
    };
    for entry in entries.iter().filter(|_| measure) {
        arranged
            .types
            .insert(crate::ui::components::file_list::file_type_label(entry));
        arranged
            .sizes
            .insert((entry.size, entry.is_dir, entry.is_calculated));
    }
    arranged.shown = shown;
    arranged
}

#[cfg(test)]
#[path = "tests/arrange.rs"]
mod tests;
