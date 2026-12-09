use super::*;
use crate::ui::workspace::{Favorites, LayoutNode, PaneState, Places, TabState};

fn workspace(favorites: &[&str], expanded: bool) -> (WorkspaceState, Places) {
    let pane = PaneState::new(TabState::new("tab".into(), "/".into()));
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
                path: "/pinned".into(),
            }],
            favorites: Favorites {
                items: favorites
                    .iter()
                    .map(|path| QuickAccessItem {
                        name: path.trim_start_matches('/').into(),
                        path: path.to_string(),
                    })
                    .collect(),
                missing: ["/gone".to_string()].into_iter().collect(),
                expanded,
            },
            cloud_root_items: Vec::new(),
            drives: Vec::new(),
            unmounted_volumes: Vec::new(),
            sidebar_nodes: Default::default(),
        },
    )
}

#[test]
fn favorites_head_the_places_and_fold() {
    let (mut state, mut places) = workspace(&["/b", "/gone"], true);
    state.refresh_sidebar(&places);
    assert!(matches!(
        state.sidebar_items[0],
        SidebarItem::Favorites { is_expanded: true }
    ));
    assert!(
        matches!(&state.sidebar_items[1], SidebarItem::Favorite { item, missing: false } if item.path == "/b")
    );
    assert!(
        matches!(&state.sidebar_items[2], SidebarItem::Favorite { item, missing: true } if item.path == "/gone")
    );
    assert!(matches!(
        state.sidebar_items[3],
        SidebarItem::Header(Message::SidebarQuickAccess)
    ));

    places.favorites.expanded = false;
    state.refresh_sidebar(&places);
    assert!(matches!(
        state.sidebar_items[0],
        SidebarItem::Favorites { is_expanded: false }
    ));
    assert!(!state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Favorite { .. })));
}

#[test]
fn no_entry_without_favorites() {
    let (mut state, places) = workspace(&[], true);
    state.refresh_sidebar(&places);
    assert!(!state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Favorites { .. })));
}
