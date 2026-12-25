//! The places a duplicate search walks: the drives, the folders of the open tabs and
//! those the user adds, each checked or not.

use super::DuplicateWindow;
use crate::i18n::{I18nContext, Message};
use crate::paths::{path_within, paths_match};
use gpui::{Context, Window};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LocationKind {
    Drive,
    /// The folder of an open tab.
    Tab,
    /// A folder the user chose.
    Added,
}

pub(super) struct Location {
    pub(super) path: String,
    /// A drive's name. A folder goes by its own name (`Location::name`).
    pub(super) label: String,
    /// The media and disk of the drive, or of the drive holding the folder.
    pub(super) disk: String,
    /// The drive's icon, or that of the drive holding the folder: it tells removable
    /// and network media apart.
    pub(super) drive_icon: &'static str,
    pub(super) kind: LocationKind,
}

impl Location {
    pub(super) fn name(&self) -> String {
        if self.kind == LocationKind::Drive {
            return self.label.clone();
        }
        self.path
            .split(std::path::is_separator)
            .rfind(|part| !part.is_empty())
            .filter(|_| !is_root(&self.path))
            .map(oxyde_core::utils::path_text::display)
            .unwrap_or_else(|| self.path.clone())
    }
}

/// A Windows drive root keeps its letter as its name.
fn is_root(path: &str) -> bool {
    path.len() <= 3 && path.chars().nth(1) == Some(':')
}

#[derive(Default)]
pub(super) struct Locations {
    items: Vec<Location>,
    selected: HashSet<String>,
}

impl Locations {
    pub(super) fn add_drive(
        &mut self,
        path: String,
        label: String,
        disk: String,
        drive_icon: &'static str,
    ) {
        self.items.push(Location {
            path,
            label,
            disk,
            drive_icon,
            kind: LocationKind::Drive,
        });
    }

    /// Lists `path` as a folder and checks it. A drive's root checks that drive, and
    /// a folder already listed is checked again rather than listed twice.
    pub(super) fn add_folder(&mut self, path: String, kind: LocationKind) {
        let listed = self.list_folder(path, kind);
        self.selected.insert(listed);
    }

    /// Lists `path` as a folder unless it is already, and gives the path it is listed by.
    pub(super) fn list_folder(&mut self, path: String, kind: LocationKind) -> String {
        if let Some(listed) = self.items.iter().find(|l| paths_match(&l.path, &path)) {
            return listed.path.clone();
        }
        // The deepest drive holding the folder: `/mnt/usb/x` is not on `/`.
        let drive = self
            .items
            .iter()
            .filter(|l| {
                l.kind == LocationKind::Drive && path_within(Path::new(&path), Path::new(&l.path))
            })
            .max_by_key(|l| l.path.len());
        let (disk, drive_icon) =
            drive.map_or((String::new(), ""), |d| (d.disk.clone(), d.drive_icon));
        self.items.push(Location {
            path: path.clone(),
            label: String::new(),
            disk,
            drive_icon,
            kind,
        });
        path
    }

    /// Takes a folder off the list. Drives stay: they are only unchecked.
    pub(super) fn remove(&mut self, path: &str) {
        let before = self.items.len();
        self.items
            .retain(|l| l.kind == LocationKind::Drive || l.path != path);
        if self.items.len() < before {
            self.selected.remove(path);
        }
    }

    pub(super) fn toggle(&mut self, path: &str) {
        if !self.selected.remove(path) {
            self.selected.insert(path.to_string());
        }
    }

    /// Checks `paths` alone, listing the folders among them that were not. They come before
    /// the other folders, where a long list shows them.
    pub(super) fn select_only(&mut self, paths: Vec<String>) {
        self.selected.clear();
        for path in paths {
            self.add_folder(path, LocationKind::Added);
        }
        let selected = &self.selected;
        self.items
            .sort_by_key(|l| l.kind != LocationKind::Drive && !selected.contains(&l.path));
    }

    pub(super) fn is_selected(&self, path: &str) -> bool {
        self.selected.contains(path)
    }

    pub(super) fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    pub(super) fn folders(&self) -> impl Iterator<Item = &Location> {
        self.items.iter().filter(|l| l.kind != LocationKind::Drive)
    }

    pub(super) fn drives(&self) -> impl Iterator<Item = &Location> {
        self.items.iter().filter(|l| l.kind == LocationKind::Drive)
    }

    pub(super) fn selected_drives(&self) -> usize {
        self.drives().filter(|d| self.is_selected(&d.path)).count()
    }

    /// The checked locations, in the list's order.
    pub(super) fn selected_paths(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|l| self.is_selected(&l.path))
            .map(|l| l.path.clone())
            .collect()
    }
}

/// Whether a tab's location is a folder on disk the search can walk: not a search,
/// the trash, the network, the Viewer, nor the list of WSL distributions.
pub(super) fn searchable_folder(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("://")
        && !path.starts_with("::{")
        && path != "__network_vincinity__"
        && ![crate::platform::WSL_ROOT, crate::platform::WSL_LEGACY_ROOT]
            .iter()
            .any(|root| paths_match(path, root))
}

/// The folders of the tabs the window opens beside.
pub(super) struct TabFolders {
    /// Those of every open tab, the active one first.
    pub(super) open: Vec<String>,
    /// That of the active pane, or those its search looked in.
    pub(super) active: Vec<String>,
}

impl DuplicateWindow {
    /// Lists the folders of the open tabs and checks those of the active pane alone. Asked
    /// again from the same place, or from one without a folder, the window keeps what the
    /// user checked.
    pub(super) fn follow_tabs(&mut self, tabs: TabFolders, cx: &mut Context<Self>) {
        for folder in tabs.open {
            self.locations.list_folder(folder, LocationKind::Tab);
        }
        if !tabs.active.is_empty() && tabs.active != self.followed {
            self.check_only(tabs.active);
        }
        cx.notify();
    }

    /// Checks `paths` alone, in view.
    pub(super) fn check_only(&mut self, paths: Vec<String>) {
        self.locations.select_only(paths.clone());
        self.sources_scroll.set_offset(Default::default());
        self.followed = paths;
    }

    /// Asks for a folder to add, in Oxyde's chooser above this window.
    pub(super) fn choose_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        let start = self
            .locations
            .folders()
            .find(|l| self.locations.is_selected(&l.path))
            .or_else(|| self.locations.folders().next())
            .map(|l| oxyde_core::utils::path_text::decode(&l.path))
            .unwrap_or_else(|| crate::workspace::WorkspaceState::home_location().into());
        let title = cx.i18n().text(Message::DuplicateAddFolderTitle).to_string();
        let accept = cx
            .i18n()
            .text(Message::DuplicateAddFolderAccept)
            .to_string();
        let this = cx.entity().downgrade();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_folder(title, accept, start, window, cx, move |_, folder, cx| {
                let folder = oxyde_core::utils::path_text::encode(&folder);
                let _ = this.update(cx, |this, cx| {
                    this.locations.add_folder(folder, LocationKind::Added);
                    cx.notify();
                });
            });
        });
    }
}

#[cfg(test)]
#[path = "tests/locations.rs"]
mod tests;
