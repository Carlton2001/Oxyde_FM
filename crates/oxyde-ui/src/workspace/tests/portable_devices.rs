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
