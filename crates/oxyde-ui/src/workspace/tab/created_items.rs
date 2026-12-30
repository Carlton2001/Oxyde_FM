//! Items an operation just created in the folder a tab shows, selected as soon as its
//! listing has them, as Explorer and Nautilus select what was pasted or compressed.
use super::TabState;
use oxyde_platform_api::models::FileEntry;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::Path;

/// What an operation created in a tab's folder, waiting for the listing that has it.
#[derive(Clone, Debug)]
pub struct CreatedItems {
    /// The folder the tab showed: once it shows another, they are forgotten.
    pub folder: String,
    /// The names no listing has had yet.
    pub names: Vec<OsString>,
    /// The column filters are cleared to show them, as for a new item.
    pub clear_filters: bool,
    /// The selection's stamp when they were set: a selection the user changed since
    /// stays as it is.
    pub stamp: u64,
    /// Some were selected already: the others join them, without scrolling again.
    pub selected: bool,
}

impl TabState {
    /// Makes the listed created items the selection, those the filters show, and has
    /// the first revealed with the least scroll. Those not listed yet wait for the next
    /// listing, as a large paste appears in several.
    pub(crate) fn select_created_items(&mut self) {
        let Some(mut created) = self.pending_created_items.take() else {
            return;
        };
        if Path::new(&created.folder) != Path::new(&self.path)
            || self.selected_paths.stamp() != created.stamp
        {
            return;
        }
        let names: HashSet<&OsStr> = created.names.iter().map(OsString::as_os_str).collect();
        let name_of = |file: &FileEntry| {
            let path = oxyde_core::utils::path_text::decode(&file.path);
            path.file_name().map(OsStr::to_owned)
        };
        let listed: HashSet<OsString> = self
            .files
            .iter()
            .filter_map(name_of)
            .filter(|name| names.contains(name.as_os_str()))
            .collect();
        if listed.is_empty() {
            self.pending_created_items = Some(created);
            return;
        }
        if created.clear_filters {
            self.clear_column_filters();
            self.update_cache();
            created.clear_filters = false;
        }
        let shown: Vec<String> = self
            .filtered_files()
            .iter()
            .filter(|file| name_of(file).is_some_and(|name| listed.contains(&name)))
            .map(|file| file.path.clone())
            .collect();
        if let Some(first) = shown.first().cloned() {
            if created.selected {
                self.selected_paths.extend(shown);
            } else {
                self.selected_paths = shown.into_iter().collect();
                self.selection_anchor = Some(first.clone());
                self.keyboard_cursor = Some(first.clone());
                self.pending_rename_reveal = Some(first);
                created.selected = true;
            }
        }
        created.names.retain(|name| !listed.contains(name));
        if !created.names.is_empty() {
            created.stamp = self.selected_paths.stamp();
            self.pending_created_items = Some(created);
        }
    }
}

#[cfg(test)]
#[path = "tests/created_items.rs"]
mod tests;
