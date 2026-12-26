use super::{Places, SidebarItem, WorkspaceState};
use oxyde_platform_api::models::QuickAccessItem;

/// What a file chooser's sidebar shows of the places, as its application asks: its
/// folders a file can be in, without the trash, and without the user's pinned ones,
/// favorites and network when it hides them.
#[derive(Debug, Default)]
pub(crate) struct ChooserPlaces {
    pub(crate) hide_pinned: bool,
    /// The application's folders, before the home folder or after the pinned ones.
    pub(crate) first: Vec<QuickAccessItem>,
    pub(crate) last: Vec<QuickAccessItem>,
}

impl ChooserPlaces {
    /// Whether `path` is one of the application's folders.
    pub(crate) fn added(&self, path: &str) -> bool {
        self.first
            .iter()
            .chain(&self.last)
            .any(|item| item.path == path)
    }
}

impl WorkspaceState {
    pub fn refresh_sidebar(&mut self, places: &Places) {
        let mut new_items = Vec::new();
        let chooser = self.chooser_places.clone();
        let pinned_shown = chooser.as_ref().is_none_or(|chooser| !chooser.hide_pinned);
        let (first, last) = match &chooser {
            Some(chooser) => (chooser.first.as_slice(), chooser.last.as_slice()),
            None => (&[][..], &[][..]),
        };
        // A file chooser lists the pinned places a file can be in.
        let pinned = places
            .pinned_items
            .iter()
            .filter(|_| pinned_shown)
            .filter(|item| chooser.is_none() || std::path::Path::new(&item.path).is_absolute());

        // As in Nautilus, the home folder heads the places, after the application's own.
        let home = dirs::home_dir().map(|home| QuickAccessItem {
            name: String::new(),
            path: home.to_string_lossy().into_owned(),
        });
        for item in first.iter().chain(home.iter()) {
            new_items.push(SidebarItem::Pinned { item: item.clone() });
        }

        // Then Oxyde's favorites and the system's pinned folders, each folding beneath its entry.
        if pinned_shown && !places.favorites.items.is_empty() {
            new_items.push(SidebarItem::Favorites {
                is_expanded: places.favorites.expanded,
            });
            if places.favorites.expanded {
                for item in &places.favorites.items {
                    let missing = places.favorites.missing.contains(&item.path);
                    new_items.push(SidebarItem::Favorite {
                        item: item.clone(),
                        missing,
                    });
                }
            }
        }

        let pinned: Vec<_> = pinned.collect();
        if !pinned.is_empty() {
            new_items.push(SidebarItem::PinnedGroup {
                is_expanded: places.pinned_expanded,
            });
            if places.pinned_expanded {
                for item in pinned {
                    new_items.push(SidebarItem::Pinned { item: item.clone() });
                }
            }
        }
        for item in last {
            new_items.push(SidebarItem::Pinned { item: item.clone() });
        }

        for item in &places.cloud_root_items {
            new_items.push(SidebarItem::CloudRoot { item: item.clone() });
        }
        new_items.push(SidebarItem::Header);

        // Nothing on a phone can be chosen: a file chooser leaves them out.
        let phones = places.portable_devices.iter().filter(|_| chooser.is_none());
        for drive in places.drives.iter().chain(phones) {
            let is_expanded = self.expanded_paths.contains(&drive.path);
            new_items.push(SidebarItem::Drive {
                drive: drive.clone(),
                is_expanded,
            });

            if is_expanded {
                self.populate_subdir(places, &drive.path, 1, &mut new_items);
            }
        }
        let shown = |volume: &crate::platform::UnmountedVolume| {
            // A phone that stopped sharing keeps its place among the drives for a moment.
            let listed = |drive: &oxyde_platform_api::models::DriveInfo| {
                drive.path == volume.id || drive.remote_path.as_deref() == Some(&volume.id)
            };
            let offered =
                chooser.is_none() || !crate::platform::platform().is_portable_path(&volume.id);
            offered && !(volume.portable && places.roots().any(listed))
        };
        for volume in places
            .unmounted_volumes
            .iter()
            .filter(|volume| shown(volume))
        {
            new_items.push(SidebarItem::Volume {
                volume: volume.clone(),
            });
        }

        new_items.push(SidebarItem::Header);
        let wsl_root = crate::platform::WSL_ROOT;
        if places
            .sidebar_nodes
            .get(wsl_root)
            .is_some_and(|nodes| !nodes.is_empty())
        {
            let is_expanded = self.expanded_paths.contains(wsl_root);
            new_items.push(SidebarItem::Linux { is_expanded });
            if is_expanded {
                self.populate_subdir(places, wsl_root, 1, &mut new_items);
            }
        }
        if pinned_shown {
            new_items.push(SidebarItem::Pinned {
                item: QuickAccessItem {
                    name: "Réseau".to_string(),
                    path: "__network_vincinity__".to_string(),
                },
            });
        }
        // The trash holds nothing to open or save.
        if chooser.is_none() {
            new_items.push(SidebarItem::Pinned {
                item: QuickAccessItem {
                    name: "Corbeille".to_string(),
                    path: "trash://".to_string(),
                },
            });
        }

        self.sidebar_items = new_items;
    }

    fn populate_subdir(
        &self,
        places: &Places,
        path: &str,
        depth: usize,
        items: &mut Vec<SidebarItem>,
    ) {
        if let Some(nodes) = places.sidebar_nodes.get(path) {
            for node in nodes {
                let is_expanded = self.expanded_paths.contains(&node.path);
                let path_copy = node.path.clone();
                items.push(SidebarItem::Directory {
                    node: node.clone(),
                    depth,
                    is_expanded,
                });

                if is_expanded {
                    self.populate_subdir(places, &path_copy, depth + 1, items);
                }
            }
        }
    }

    pub fn toggle_sidebar_path(&mut self, places: &Places, path: String) {
        if self.expanded_paths.contains(&path) {
            self.expanded_paths.remove(&path);
        } else {
            self.expanded_paths.insert(path);
        }
        self.refresh_sidebar(places);
    }

    pub fn collapse_all_sidebar_path(&mut self, places: &Places, path: String) {
        let norm_path = path.replace("\\", "/");
        let target_prefix = if norm_path.ends_with("/") {
            norm_path.clone()
        } else {
            format!("{}/", norm_path)
        };
        self.expanded_paths.retain(|p| {
            let norm_p = p.replace("\\", "/");
            norm_p != norm_path && !norm_p.starts_with(&target_prefix)
        });
        self.refresh_sidebar(places);
    }
}

#[cfg(test)]
#[path = "tests/cloud_roots.rs"]
mod cloud_root_tests;

#[cfg(test)]
#[path = "tests/linux.rs"]
mod linux_tests;

#[cfg(test)]
#[path = "tests/favorites.rs"]
mod favorite_tests;

#[cfg(test)]
#[path = "tests/portable_devices.rs"]
mod portable_device_tests;

#[cfg(test)]
#[path = "tests/chooser_places.rs"]
mod chooser_place_tests;
