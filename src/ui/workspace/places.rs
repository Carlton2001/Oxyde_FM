//! The places every main window's sidebar lists: pinned folders, favorites, cloud
//! roots, drives and volumes, and the subfolders read for unfolded rows.

use super::Favorites;
use oxyde_lib::models::{DriveInfo, QuickAccessItem, SidebarNode};

#[derive(Default)]
pub struct Places {
    pub pinned_items: Vec<QuickAccessItem>,
    pub favorites: Favorites,
    pub cloud_root_items: Vec<QuickAccessItem>,
    pub drives: Vec<DriveInfo>,
    pub unmounted_volumes: Vec<oxyde_lib::platform::UnmountedVolume>,
    /// Subfolders of the sidebar rows read so far, by folder.
    pub sidebar_nodes: std::collections::HashMap<String, Vec<SidebarNode>>,
}
