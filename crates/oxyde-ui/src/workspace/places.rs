//! The places every main window's sidebar lists: pinned folders, favorites, cloud
//! roots, drives and volumes, and the subfolders read for unfolded rows.

use super::Favorites;
use oxyde_platform_api::models::{DriveInfo, QuickAccessItem, SidebarNode};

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
}
