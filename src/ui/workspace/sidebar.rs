use super::{Places, SidebarItem, WorkspaceState};
use crate::ui::i18n::Message;
use oxyde_lib::models::QuickAccessItem;

impl WorkspaceState {
    pub fn refresh_sidebar(&mut self, places: &Places) {
        let mut new_items = Vec::new();

        // Oxyde's favorites head the places, above the home folder.
        if !places.favorites.items.is_empty() {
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

        // As in Nautilus, the home folder heads the bookmarks without being one of them.
        let home = dirs::home_dir().map(|home| QuickAccessItem {
            name: String::new(),
            path: home.to_string_lossy().into_owned(),
        });
        if home.is_some() || !places.pinned_items.is_empty() {
            new_items.push(SidebarItem::Header(Message::SidebarQuickAccess));
            for item in home.iter().chain(&places.pinned_items) {
                new_items.push(SidebarItem::Pinned { item: item.clone() });
            }
        }

        for item in &places.cloud_root_items {
            new_items.push(SidebarItem::CloudRoot { item: item.clone() });
        }
        new_items.push(SidebarItem::Header(Message::SidebarDrives));

        for drive in &places.drives {
            let is_expanded = self.expanded_paths.contains(&drive.path);
            new_items.push(SidebarItem::Drive {
                drive: drive.clone(),
                is_expanded,
            });

            if is_expanded {
                self.populate_subdir(places, &drive.path, 1, &mut new_items);
            }
        }
        for volume in &places.unmounted_volumes {
            new_items.push(SidebarItem::Volume {
                volume: volume.clone(),
            });
        }

        new_items.push(SidebarItem::Header(Message::SidebarLocations));
        let wsl_root = oxyde_lib::platform::WSL_ROOT;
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
        new_items.push(SidebarItem::Pinned {
            item: QuickAccessItem {
                name: "Réseau".to_string(),
                path: "__network_vincinity__".to_string(),
            },
        });
        new_items.push(SidebarItem::Pinned {
            item: QuickAccessItem {
                name: "Corbeille".to_string(),
                path: "trash://".to_string(),
            },
        });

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
