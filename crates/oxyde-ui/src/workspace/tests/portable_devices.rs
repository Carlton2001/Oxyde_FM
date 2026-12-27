use super::*;
use crate::workspace::{LayoutNode, PaneState, TabState};
use oxyde_platform_api::models::{DriveInfo, SidebarNode};

fn device(path: &str, drive_type: &str) -> DriveInfo {
    DriveInfo {
        path: path.into(),
        label: "Pixel 7".into(),
        drive_type: drive_type.into(),
        total_bytes: 0,
        free_bytes: 0,
        media_type: None,
        physical_id: None,
        remote_path: None,
        file_system: None,
        volume_bytes: 0,
        volume_id: None,
        device: None,
        disk_model: None,
        locked: false,
    }
}

#[test]
fn a_phone_follows_the_drives_and_unfolds_its_storage() {
    let phone = "mtp://Pixel 7";
    let mut places = Places {
        drives: vec![device(r"C:\", "fixed")],
        portable_devices: vec![device(phone, crate::platform::PORTABLE_DRIVE)],
        ..Default::default()
    };
    places.sidebar_nodes.insert(
        phone.into(),
        vec![SidebarNode {
            name: "Stockage interne".into(),
            path: format!("{phone}/Stockage interne"),
            is_hidden: false,
            is_system: false,
            has_subdirs: true,
        }],
    );
    let pane = PaneState::new(TabState::new("tab".into(), r"C:\".into()));
    let mut state = WorkspaceState {
        active_pane_id: pane.id.clone(),
        layout: LayoutNode::Pane(Box::new(pane)),
        expanded_paths: Default::default(),
        sidebar_items: Vec::new(),
        closed_tabs: Default::default(),
        chooser_places: None,
    };
    state.toggle_sidebar_path(&places, phone.into());
    let shown = |state: &WorkspaceState| -> Vec<String> {
        state
            .sidebar_items
            .iter()
            .filter_map(|item| match item {
                SidebarItem::Drive { drive, .. } => Some(drive.path.clone()),
                SidebarItem::Directory { node, .. } => Some(node.path.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        shown(&state),
        [r"C:\", phone, "mtp://Pixel 7/Stockage interne"]
    );
    // A file chooser offers only what it can choose.
    state.chooser_places = Some(Default::default());
    state.refresh_sidebar(&places);
    assert_eq!(shown(&state), [r"C:\"]);
}

#[test]
fn a_phone_that_shares_nothing_is_one_dimmed_row() {
    let phone = "mtp://Pixel 7";
    let unshared = crate::platform::UnmountedVolume {
        id: phone.into(),
        label: "Pixel 7".into(),
        size: 0,
        removable: true,
        portable: true,
        locked: false,
        file_system: None,
        volume_id: None,
        device: None,
        disk_model: None,
        media_type: None,
        physical_id: None,
    };
    let mut places = Places {
        unmounted_volumes: vec![unshared],
        ..Default::default()
    };
    let pane = PaneState::new(TabState::new("tab".into(), "/".into()));
    let mut state = WorkspaceState {
        active_pane_id: pane.id.clone(),
        layout: LayoutNode::Pane(Box::new(pane)),
        expanded_paths: Default::default(),
        sidebar_items: Vec::new(),
        closed_tabs: Default::default(),
        chooser_places: None,
    };
    let rows = |state: &WorkspaceState| {
        let count = |test: fn(&SidebarItem) -> bool| {
            state.sidebar_items.iter().filter(|item| test(item)).count()
        };
        (
            count(|item| matches!(item, SidebarItem::Drive { .. })),
            count(|item| matches!(item, SidebarItem::Volume { .. })),
        )
    };
    state.refresh_sidebar(&places);
    assert_eq!(rows(&state), (0, 1));
    // It stopped sharing a moment ago, and its row among the drives is still there.
    places.portable_devices = vec![device(phone, crate::platform::PORTABLE_DRIVE)];
    state.refresh_sidebar(&places);
    assert_eq!(rows(&state), (1, 0));
    // A file chooser cannot choose in it; a phone Linux mounts has paths.
    places.portable_devices.clear();
    state.chooser_places = Some(Default::default());
    state.refresh_sidebar(&places);
    let mountable = usize::from(!cfg!(target_os = "windows"));
    assert_eq!(rows(&state), (0, mountable));
}
