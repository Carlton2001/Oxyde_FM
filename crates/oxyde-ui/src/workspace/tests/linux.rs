use super::*;
use crate::platform::WSL_ROOT;
use crate::workspace::{LayoutNode, PaneState, Places, TabState};
use oxyde_platform_api::models::SidebarNode;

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
            pinned_items: Vec::new(),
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

fn distribution(name: &str) -> SidebarNode {
    SidebarNode {
        name: name.into(),
        path: format!(r"{WSL_ROOT}\{name}"),
        is_hidden: false,
        is_system: false,
        has_subdirs: true,
    }
}

#[test]
fn no_row_without_a_distribution() {
    let (mut state, mut places) = workspace();
    state.refresh_sidebar(&places);
    assert!(!state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Linux { .. })));
    places.sidebar_nodes.insert(WSL_ROOT.into(), Vec::new());
    state.refresh_sidebar(&places);
    assert!(!state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Linux { .. })));
}

#[test]
fn distributions_appear_under_the_expanded_row_before_the_network() {
    let (mut state, mut places) = workspace();
    places.sidebar_nodes.insert(
        WSL_ROOT.into(),
        vec![distribution("FedoraLinux-44"), distribution("Ubuntu")],
    );
    state.refresh_sidebar(&places);
    let row = state
        .sidebar_items
        .iter()
        .position(|item| matches!(item, SidebarItem::Linux { is_expanded: false }))
        .unwrap();
    assert!(matches!(state.sidebar_items[row - 1], SidebarItem::Header));
    assert!(
        matches!(&state.sidebar_items[row + 1], SidebarItem::Pinned { item } if item.path == "__network_vincinity__")
    );

    state.toggle_sidebar_path(&places, WSL_ROOT.into());
    assert!(matches!(
        state.sidebar_items[row],
        SidebarItem::Linux { is_expanded: true }
    ));
    assert!(
        matches!(&state.sidebar_items[row + 1], SidebarItem::Directory { node, depth: 1, .. } if node.name == "FedoraLinux-44")
    );
    assert!(
        matches!(&state.sidebar_items[row + 2], SidebarItem::Directory { node, depth: 1, .. } if node.name == "Ubuntu")
    );
    assert!(
        matches!(&state.sidebar_items[row + 3], SidebarItem::Pinned { item } if item.path == "__network_vincinity__")
    );
}
