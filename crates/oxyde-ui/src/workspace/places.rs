//! The places every main window's sidebar lists: pinned folders, favorites, cloud
//! roots, drives and volumes, and the subfolders read for unfolded rows.

use super::Favorites;
use crate::paths::{path_within, paths_match};
use oxyde_core::models::error::NotEnoughSpace;
use oxyde_platform_api::models::{DriveInfo, QuickAccessItem, SidebarNode};
use std::path::Path;

#[derive(Default)]
pub struct Places {
    pub pinned_items: Vec<QuickAccessItem>,
    pub favorites: Favorites,
    /// The sidebar's Pinned entry lists its folders beneath it.
    pub pinned_expanded: bool,
    pub cloud_root_items: Vec<QuickAccessItem>,
    pub drives: Vec<DriveInfo>,
    pub unmounted_volumes: Vec<crate::platform::UnmountedVolume>,
    /// Phones and cameras without a path (Windows), apart from the drives. Those Linux
    /// mounts are drives.
    pub portable_devices: Vec<DriveInfo>,
    /// Subfolders of the sidebar rows read so far, by folder.
    pub sidebar_nodes: std::collections::HashMap<String, Vec<SidebarNode>>,
}

impl Places {
    /// The drives then the portable devices, as the sidebar lists them.
    pub(crate) fn roots(&self) -> impl Iterator<Item = &DriveInfo> {
        self.drives.iter().chain(&self.portable_devices)
    }

    /// The drive that lacks room, unless its volume is mounted where the sidebar lists none:
    /// in a folder of another drive, for instance.
    pub(crate) fn without_room(&self, missing: &NotEnoughSpace) -> Option<&DriveInfo> {
        let mount = missing.mount.as_deref();
        let holding = |drive: &&DriveInfo| {
            path_within(Path::new(&missing.folder), Path::new(&drive.path))
                && mount.is_none_or(|mount| path_within(Path::new(&drive.path), Path::new(mount)))
        };
        self.roots()
            .filter(holding)
            .max_by_key(|drive| Path::new(&drive.path).components().count())
            .or_else(|| {
                self.roots()
                    .find(|drive| mount.is_some_and(|mount| paths_match(&drive.path, mount)))
            })
    }
}

#[cfg(test)]
#[path = "tests/without_room.rs"]
mod tests;
