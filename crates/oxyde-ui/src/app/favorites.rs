//! Oxyde's own favorite folders: a list kept in its configuration, apart from the
//! pinned folders the system file manager shares. The sidebar heads its places with
//! them; a folder found missing stays listed, unavailable, until the user removes it.
use super::OxydeApp;
use crate::paths::paths_match;
use gpui::*;
use oxyde_platform_api::models::QuickAccessItem;
use std::collections::HashSet;

/// A favorite named after its folder, or after its path for a drive's root.
pub(crate) fn item(path: &str) -> QuickAccessItem {
    let name = std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string());
    QuickAccessItem {
        name,
        path: path.to_string(),
    }
}

/// Whether a folder can become a favorite: one reached by its path, not a place of
/// Oxyde's own (the trash, the network) nor a folder inside an archive.
pub(crate) fn eligible(path: &str, in_archive: bool) -> bool {
    !in_archive && std::path::Path::new(path).is_absolute()
}

/// `favorites` once `paths` were added at the end or removed, each once.
pub(crate) fn changed(favorites: &[String], paths: &[String], remove: bool) -> Vec<String> {
    let mut result: Vec<String> = favorites.to_vec();
    for path in paths {
        let present = result.iter().any(|favorite| paths_match(favorite, path));
        if remove {
            result.retain(|favorite| !paths_match(favorite, path));
        } else if !present {
            result.push(path.clone());
        }
    }
    result
}

/// Whether the favorite is there to open. A folder that refuses access still is, as a share
/// that asks to sign in.
fn present(path: &str) -> bool {
    match std::fs::metadata(path) {
        Ok(metadata) => metadata.is_dir(),
        Err(error) => {
            error.kind() == std::io::ErrorKind::PermissionDenied
                || crate::platform::platform().sign_in_may_help(
                    path,
                    error.raw_os_error(),
                    std::time::Duration::ZERO,
                )
        }
    }
}

impl OxydeApp {
    pub(crate) fn is_favorite(&self, path: &str) -> bool {
        self.places
            .favorites
            .items
            .iter()
            .any(|item| paths_match(&item.path, path))
    }

    /// Adds `paths` to the favorites, or removes them.
    pub(crate) fn change_favorites(
        &mut self,
        paths: Vec<String>,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        let favorites = changed(&self.config.favorites, &paths, remove);
        if favorites == self.config.favorites {
            return;
        }
        self.config.favorites = favorites;
        self.places.favorites.items = self
            .config
            .favorites
            .iter()
            .map(|path| item(path))
            .collect();
        let kept: HashSet<&str> = self.config.favorites.iter().map(String::as_str).collect();
        self.places
            .favorites
            .missing
            .retain(|path| kept.contains(path.as_str()));
        self.drop_vanished_press(super::PlaceList::Favorites);
        if self.places.favorites.items.is_empty()
            && self.pinned_rail_open == Some(super::PlaceList::Favorites)
        {
            self.pinned_rail_open = None;
        }
        self.refresh_sidebars();
        self.save_preferences(cx);
        self.refresh_taskbar_menu(cx);
        if !remove {
            self.check_favorites(cx);
        }
        cx.notify();
    }

    /// Whether the menu of `list` can show: from the rail, or beside its folded entry
    /// in the expanded sidebar.
    pub(crate) fn place_menu_available(&self, list: super::PlaceList) -> bool {
        self.sidebar_collapsed || !self.place_list_expanded(list)
    }

    /// Whether the expanded sidebar lists the folders of `list` beneath its entry.
    pub(crate) fn place_list_expanded(&self, list: super::PlaceList) -> bool {
        match list {
            super::PlaceList::Favorites => self.places.favorites.expanded,
            super::PlaceList::Pinned => self.places.pinned_expanded,
        }
    }

    /// The menu of pinned or favorite folders on screen.
    pub(crate) fn shown_place_menu(&self) -> Option<super::PlaceList> {
        self.pinned_rail_open
            .filter(|list| self.place_menu_available(*list))
    }

    pub(crate) fn toggle_place_list_expanded(
        &mut self,
        list: super::PlaceList,
        cx: &mut Context<Self>,
    ) {
        // Unfolded, the folders list themselves: their menu has no place left, and the
        // other list's would stay beside an entry that moved.
        if self.pinned_rail_open.is_some() {
            self.pinned_rail_open = None;
            self.pinned_rail_by_hover = false;
        }
        match list {
            super::PlaceList::Favorites => {
                self.places.favorites.expanded = !self.places.favorites.expanded;
                self.config.favorites_collapsed = !self.places.favorites.expanded;
            }
            super::PlaceList::Pinned => {
                self.places.pinned_expanded = !self.places.pinned_expanded;
                self.config.pinned_collapsed = !self.places.pinned_expanded;
            }
        }
        self.refresh_sidebars();
        self.save_preferences(cx);
        cx.notify();
    }

    /// Looks off the UI thread for the favorites that went missing or came back. One
    /// check at a time: a dead network share may hold it for long.
    pub(crate) fn check_favorites(&mut self, cx: &mut Context<Self>) {
        if self.favorites_checking || self.config.favorites.is_empty() {
            return;
        }
        self.favorites_checking = true;
        let paths = self.config.favorites.clone();
        cx.spawn(async move |this, cx| {
            let missing = tokio::task::spawn_blocking(move || {
                paths
                    .into_iter()
                    .filter(|path| !present(path))
                    .collect::<HashSet<String>>()
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.favorites_checking = false;
                let Ok(mut missing) = missing else { return };
                // Only the favorites still listed: one removed meanwhile is gone.
                missing.retain(|path| this.config.favorites.contains(path));
                if missing != this.places.favorites.missing {
                    this.places.favorites.missing = missing;
                    this.refresh_sidebars();
                    this.refresh_taskbar_menu(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "favorites/tests/list.rs"]
mod tests;
