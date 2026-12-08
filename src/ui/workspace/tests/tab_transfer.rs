use super::*;

fn two_tabs() -> (WorkspaceState, String) {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    state.add_tab(&pane, "/second".into(), true);
    (state, pane)
}

#[test]
fn the_last_location_of_a_workspace_stays() {
    let state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    assert!(!state.can_detach_tab(&pane, 0));
    let (state, pane) = two_tabs();
    assert!(state.can_detach_tab(&pane, 1));
    assert!(!state.can_detach_tab(&pane, 2));
}

#[test]
fn a_detached_tab_keeps_its_identity_and_leaves_the_others_shown() {
    let (mut state, pane) = two_tabs();
    let id = state.find_pane(&pane).unwrap().tabs[1].id.clone();
    let tab = state.detach_tab(&pane, 1).unwrap();
    assert_eq!(tab.id, id);
    assert_eq!(tab.path, "/second");
    let left = state.find_pane(&pane).unwrap();
    assert_eq!(left.tabs.len(), 1);
    assert_eq!(left.active_tab_index, 0);

    let other = WorkspaceState::with_tab(tab);
    let shown = other.find_pane(&other.active_pane_id).unwrap();
    assert_eq!(shown.tabs.len(), 1);
    assert_eq!(shown.active_tab().id, id);
}

#[test]
fn a_pane_left_empty_goes_with_the_tab() {
    let mut state = WorkspaceState::new();
    let first = state.active_pane_id.clone();
    let second = state.add_panel_right().unwrap();
    let tab = state.detach_tab(&second, 0).unwrap();
    assert!(!tab.is_viewer());
    assert!(state.find_pane(&second).is_none());
    assert_eq!(state.active_pane_id, first);
}
