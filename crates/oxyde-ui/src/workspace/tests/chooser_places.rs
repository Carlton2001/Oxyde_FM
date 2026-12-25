use super::*;
use crate::workspace::{Favorites, LayoutNode, PaneState, Places, TabState};

/// An absolute path on every system, as the chooser keeps only those.
fn absolute(name: &str) -> String {
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn item(name: &str, path: String) -> QuickAccessItem {
    QuickAccessItem {
        name: name.into(),
        path,
    }
}

fn workspace(chooser: Option<ChooserPlaces>) -> (WorkspaceState, Places) {
    let pane = PaneState::new(TabState::new("tab".into(), absolute("tab")));
    (
        WorkspaceState {
            active_pane_id: pane.id.clone(),
            layout: LayoutNode::Pane(Box::new(pane)),
            expanded_paths: Default::default(),
            sidebar_items: Vec::new(),
            closed_tabs: Default::default(),
            chooser_places: chooser.map(std::sync::Arc::new),
        },
        Places {
            pinned_items: vec![
                item("Pinned", absolute("pinned")),
                item("Recent", "shell:recent".into()),
            ],
            favorites: Favorites {
                items: vec![item("Favorite", absolute("favorite"))],
                missing: Default::default(),
                expanded: true,
            },
            pinned_expanded: true,
            cloud_root_items: Vec::new(),
            drives: Vec::new(),
            unmounted_volumes: Vec::new(),
            portable_devices: Vec::new(),
            sidebar_nodes: Default::default(),
        },
    )
}

fn pinned_paths(state: &WorkspaceState) -> Vec<String> {
    state
        .sidebar_items
        .iter()
        .filter_map(|entry| match entry {
            SidebarItem::Pinned { item } => Some(item.path.clone()),
            _ => None,
        })
        .collect()
}

fn has_favorites(state: &WorkspaceState) -> bool {
    state
        .sidebar_items
        .iter()
        .any(|entry| matches!(entry, SidebarItem::Favorites { .. }))
}

#[test]
fn a_main_window_lists_every_place_with_the_trash() {
    let (mut state, places) = workspace(None);
    state.refresh_sidebar(&places);
    let pinned = pinned_paths(&state);
    assert!(has_favorites(&state));
    assert!(pinned.contains(&"shell:recent".to_string()));
    assert!(pinned.contains(&"__network_vincinity__".to_string()));
    assert!(pinned.contains(&"trash://".to_string()));
}

#[test]
fn a_file_chooser_lists_folders_without_the_trash() {
    let (mut state, places) = workspace(Some(ChooserPlaces::default()));
    state.refresh_sidebar(&places);
    let pinned = pinned_paths(&state);
    assert!(has_favorites(&state));
    assert!(pinned.contains(&absolute("pinned")));
    assert!(pinned.contains(&"__network_vincinity__".to_string()));
    assert!(!pinned.contains(&"shell:recent".to_string()));
    assert!(!pinned.contains(&"trash://".to_string()));
}

#[test]
fn an_application_adds_its_folders_around_the_pinned_ones() {
    let chooser = ChooserPlaces {
        hide_pinned: false,
        first: vec![item("First", absolute("first"))],
        last: vec![item("Last", absolute("last"))],
    };
    let (mut state, places) = workspace(Some(chooser));
    state.refresh_sidebar(&places);
    let pinned = pinned_paths(&state);
    let position = |path: &str| pinned.iter().position(|pinned| pinned == path).unwrap();
    assert_eq!(position(&absolute("first")), 0);
    assert!(position(&absolute("pinned")) < position(&absolute("last")));
    assert!(position(&absolute("last")) < position("__network_vincinity__"));
    let added = state.chooser_places.as_ref().unwrap();
    assert!(added.added(&absolute("first")) && added.added(&absolute("last")));
    assert!(!added.added(&absolute("pinned")));
}

#[test]
fn an_application_hiding_pinned_places_keeps_only_its_own_and_home() {
    let chooser = ChooserPlaces {
        hide_pinned: true,
        first: vec![item("First", absolute("first"))],
        last: Vec::new(),
    };
    let (mut state, places) = workspace(Some(chooser));
    state.refresh_sidebar(&places);
    let pinned = pinned_paths(&state);
    assert!(!has_favorites(&state));
    assert_eq!(pinned[0], absolute("first"));
    assert!(!pinned.contains(&absolute("pinned")));
    assert!(!pinned.contains(&"__network_vincinity__".to_string()));
    assert!(!pinned.contains(&"trash://".to_string()));
}
