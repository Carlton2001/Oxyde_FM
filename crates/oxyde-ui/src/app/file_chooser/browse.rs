//! What choosing does: an entry opened in the list enters a folder, or chooses a file,
//! or saves over it under its name; Enter opens a single entry and chooses several;
//! the button that accepts chooses what is selected, or where it saves.
use super::network::is_network_location;
use super::{Browsed, ChooserForm};
use crate::platform::FileChooserPurpose;
use gpui::*;
use oxyde_platform_api::models::FileEntry;
use std::path::PathBuf;

impl Browsed {
    /// Whether the folder open is listed by address, where nothing can be chosen.
    pub(super) fn in_network(&self) -> bool {
        is_network_location(&self.folder)
    }

    /// Whether the folder open is one to choose, or save in: not a search's results,
    /// the trash or a location of the Shell, whose entries may still be chosen, nor
    /// the network listed by address.
    pub(super) fn folder_choosable(&self) -> bool {
        !self.in_network() && !self.folder.contains("://") && !self.folder.starts_with("::{")
    }

    /// The folder selected alone, which the button opens instead of saving.
    pub(super) fn selected_folder(&self) -> Option<String> {
        match &self.selected[..] {
            [entry] if entry.is_dir => Some(entry.path.clone()),
            _ => None,
        }
    }
}

impl ChooserForm {
    /// An entry opened in the list, by a double press or its menu, that the window
    /// does not enter: a file is chosen, or saved over under its name.
    pub(super) fn open_file(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.directory || self.browsed(cx).in_network() {
            return;
        }
        if self.saving() {
            self.take_name(&path, cx);
            self.save(window, cx);
        } else {
            let path = oxyde_core::utils::path_text::decode(&path);
            self.finish(Some(vec![path]), window, cx);
        }
    }

    /// Enter in the list: a single entry opens, as on a double press; several are chosen.
    pub(super) fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browsed = self.browsed(cx);
        match &browsed.selected[..] {
            [entry] if entry.is_dir => self.show_folder(entry.path.clone(), cx),
            [entry] => self.open_file(entry.path.clone(), window, cx),
            // Enter does what the button does, and only when the button could.
            _ if self.can_accept(cx) => self.accept(window, cx),
            _ => {}
        }
    }

    /// Whether the button that accepts has something to choose, or a name to save under.
    pub(super) fn can_accept(&self, cx: &App) -> bool {
        // Asked at each frame: two entries tell one selected from several.
        let browsed = self.browsed_up_to(2, cx);
        // Servers and shares listed by address are opened, not chosen.
        if self.awaits_interaction() || browsed.in_network() {
            return false;
        }
        match self.purpose {
            FileChooserPurpose::Save { .. } => {
                !self.typed_name(cx).is_empty() || browsed.selected_folder().is_some()
            }
            // Folders: those selected, else the one open, when it is one.
            _ if self.directory => !browsed.selected.is_empty() || browsed.folder_choosable(),
            _ => !browsed.selected.is_empty(),
        }
    }

    /// The button that accepts. Folders: those selected, else the one open unless it is
    /// a search's results or another place that is no folder; saving several files, the
    /// one folder that holds them. Files: the files selected; a
    /// single folder selected opens instead, as in GTK. Saving one file: the name typed.
    pub(super) fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let browsed = self.browsed(cx);
        if browsed.in_network() {
            return;
        }
        if matches!(self.purpose, FileChooserPurpose::Save { .. }) {
            self.save(window, cx);
            return;
        }
        let decode = |entry: &FileEntry| oxyde_core::utils::path_text::decode(&entry.path);
        if self.directory {
            let chosen: Vec<PathBuf> = if browsed.selected.is_empty() {
                if !browsed.folder_choosable() {
                    return;
                }
                vec![oxyde_core::utils::path_text::decode(&browsed.folder)]
            } else {
                browsed.selected.iter().map(decode).collect()
            };
            match (&self.purpose, &chosen[..]) {
                (FileChooserPurpose::SaveFiles { .. }, [folder]) => {
                    self.save_files(folder.clone(), window, cx)
                }
                (FileChooserPurpose::SaveFiles { .. }, _) => {}
                _ => self.finish(Some(chosen), window, cx),
            }
            return;
        }
        let files: Vec<PathBuf> = browsed
            .selected
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(decode)
            .collect();
        if !files.is_empty() {
            self.finish(Some(files), window, cx);
        } else if let Some(folder) = browsed.selected_folder() {
            self.show_folder(folder, cx);
        }
    }
}

#[cfg(test)]
#[path = "tests/browse.rs"]
mod tests;
