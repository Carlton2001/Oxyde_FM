use super::*;
use crate::workspace::{Favorites, LayoutNode, PaneState, Places, TabState};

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
            pinned_expanded: true,
            cloud_root_items: vec![QuickAccessItem {
                name: "Cloud".into(),
                path: "/cloud".into(),
            }],
            drives: Vec::new(),
            unmounted_volumes: Vec::new(),
            portable_devices: Vec::new(),
            sidebar_nodes: Default::default(),
        },
    )
}

fn position(state: &WorkspaceState, found: impl Fn(&SidebarItem) -> bool) -> usize {
    state.sidebar_items.iter().position(found).unwrap()
}

#[test]
fn home_heads_the_favorites_then_the_pinned_folders_then_the_clouds() {
    let (mut state, places) = workspace(&["/b", "/gone"], true);
    state.refresh_sidebar(&places);
    if dirs::home_dir().is_some() {
        assert!(
            matches!(&state.sidebar_items[0], SidebarItem::Pinned { item } if item.name.is_empty())
        );
    }
    let favorites = position(&state, |item| {
        matches!(item, SidebarItem::Favorites { is_expanded: true })
    });
    assert!(
        matches!(&state.sidebar_items[favorites + 1], SidebarItem::Favorite { item, missing: false } if item.path == "/b")
    );
    assert!(
        matches!(&state.sidebar_items[favorites + 2], SidebarItem::Favorite { item, missing: true } if item.path == "/gone")
    );
    assert!(matches!(
        state.sidebar_items[favorites + 3],
        SidebarItem::PinnedGroup { is_expanded: true }
    ));
    assert!(
        matches!(&state.sidebar_items[favorites + 4], SidebarItem::Pinned { item } if item.path == "/pinned")
    );
    assert!(
        matches!(&state.sidebar_items[favorites + 5], SidebarItem::CloudRoot { item } if item.path == "/cloud")
    );
    assert!(matches!(
        state.sidebar_items[favorites + 6],
        SidebarItem::Header
    ));
}

#[test]
fn each_group_folds_on_its_own() {
    let (mut state, mut places) = workspace(&["/b"], false);
    state.refresh_sidebar(&places);
    assert!(state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Favorites { is_expanded: false })));
    assert!(!state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Favorite { .. })));
    assert!(state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Pinned { item } if item.path == "/pinned")));

    places.favorites.expanded = true;
    places.pinned_expanded = false;
    state.refresh_sidebar(&places);
    let group = position(&state, |item| {
        matches!(item, SidebarItem::PinnedGroup { is_expanded: false })
    });
    assert!(
        matches!(&state.sidebar_items[group + 1], SidebarItem::CloudRoot { item } if item.path == "/cloud")
    );
    assert!(state
        .sidebar_items
        .iter()
        .any(|item| matches!(item, SidebarItem::Favorite { .. })));
}

#[test]
fn no_entry_without_favorites_or_pinned_folders() {
    let (mut state, mut places) = workspace(&[], true);
    places.pinned_items.clear();
    state.refresh_sidebar(&places);
    assert!(!state.sidebar_items.iter().any(|item| matches!(
        item,
        SidebarItem::Favorites { .. } | SidebarItem::PinnedGroup { .. }
    )));
}
