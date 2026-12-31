//! What a file chooser keeps between windows, in the preferences as
//! `file_chooser_options`: its view, its sort, the sidebar's width and the folder the
//! last one ended in, and the last folder each application chose in.
use crate::workspace::{SortColumn, SortDirection, ViewMode};

/// Kept in the preferences as `file_chooser_options`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    /// The details unless chosen otherwise, unlike the main window's tabs.
    pub(super) view: ViewMode,
    pub(super) gallery: bool,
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
            gallery: false,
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

#[cfg(test)]
#[path = "tests/options.rs"]
mod tests;
