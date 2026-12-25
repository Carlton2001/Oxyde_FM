use super::*;
use crate::workspace::{LayoutNode, PaneState, Places, TabState};
fn workspace() -> (WorkspaceState, Places) {
    let pane = PaneState::new(TabState::new("tab".into(), "C:\\".into()));
    (
        WorkspaceState {
            active_pane_id: pane.id.clone(),
            layout: LayoutNode::Pane(Box::new(pane)),
            expanded_paths: Default::default(),
            sidebar_items: Vec::new(),
            closed_tabs: Default::default(),
            chooser_places: None,
        },
        Places {
            pinned_items: vec![QuickAccessItem {
                name: "Pinned".into(),
                path: "C:\\Pinned".into(),
            }],
            favorites: Default::default(),
            pinned_expanded: true,
            cloud_root_items: Vec::new(),
            drives: Vec::new(),
            unmounted_volumes: Vec::new(),
            portable_devices: Vec::new(),
            sidebar_nodes: Default::default(),
        },
    )
}
#[test]
fn cloud_roots_follow_pins_before_drive_separator() {
    let (mut state, mut places) = workspace();
    places.cloud_root_items.push(QuickAccessItem {
        name: "Cloud Drive".into(),
        path: "C:\\Cloud".into(),
    });
    state.refresh_sidebar(&places);
    // Linux heads the pins with the home folder.
    let pinned = state
        .sidebar_items
        .iter()
        .position(|i| matches!(i, SidebarItem::Pinned { item } if item.path == "C:\\Pinned"))
        .unwrap();
    assert!(
        matches!(&state.sidebar_items[pinned + 1], SidebarItem::CloudRoot { item } if item.path == "C:\\Cloud")
    );
    assert!(matches!(
        state.sidebar_items[pinned + 2],
        SidebarItem::Header
    ));
    state.refresh_sidebar(&places);
    assert_eq!(
        state
            .sidebar_items
            .iter()
            .filter(|i| matches!(i, SidebarItem::CloudRoot { .. }))
            .count(),
        1
    );
}
#[test]
fn no_entry_without_available_roots() {
    let (mut state, mut places) = workspace();
    state.refresh_sidebar(&places);
    assert!(!state
        .sidebar_items
        .iter()
        .any(|i| matches!(i, SidebarItem::CloudRoot { .. })));
    places.cloud_root_items.push(QuickAccessItem {
        name: "Cloud Drive".into(),
        path: "C:\\Cloud".into(),
    });
    state.refresh_sidebar(&places);
    places.cloud_root_items.clear();
    state.refresh_sidebar(&places);
    assert!(!state
        .sidebar_items
        .iter()
        .any(|i| matches!(i, SidebarItem::CloudRoot { .. })));
}
