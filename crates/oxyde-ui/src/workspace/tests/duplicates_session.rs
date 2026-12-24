use super::*;
use crate::app::duplicate_tab::{duplicates_path, is_duplicates_path};

fn restored(state: &WorkspaceState) -> WorkspaceState {
    let json = serde_json::to_string(&state.saved_snapshot(260.0)).unwrap();
    WorkspaceState::from_saved_snapshot(serde_json::from_str(&json).unwrap())
        .unwrap()
        .0
}

fn search() -> String {
    duplicates_path(&["C:/".into()], Default::default())
}

#[test]
fn a_duplicate_search_does_not_come_back_with_the_session() {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    let first = state.find_pane(&pane).unwrap().active_tab().path.clone();
    state.add_tab(&pane, search(), true);
    state.add_tab(&pane, "C:/last".into(), true);
    for (active, expected) in [(0, 0), (1, 1), (2, 1)] {
        state.find_pane_mut(&pane).unwrap().active_tab_index = active;
        let after = restored(&state);
        let pane = after.find_pane(&pane).unwrap();
        let paths: Vec<_> = pane.tabs.iter().map(|tab| tab.path.as_str()).collect();
        assert_eq!(paths, [first.as_str(), "C:/last"]);
        assert_eq!(pane.active_tab_index, expected, "from {active}");
    }
}

#[test]
fn the_last_tab_kept_becomes_active_after_a_search_at_the_end() {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    state.add_tab(&pane, search(), true);
    assert_eq!(
        restored(&state).find_pane(&pane).unwrap().active_tab_index,
        0
    );
}

#[test]
fn a_pane_holding_only_a_search_opens_home() {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    state.find_pane_mut(&pane).unwrap().tabs[0].path = search();
    let after = restored(&state);
    let tabs = &after.find_pane(&pane).unwrap().tabs;
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].path, WorkspaceState::home_location());
}

#[test]
fn histories_forget_duplicate_searches() {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    let tab = &mut state.find_pane_mut(&pane).unwrap().tabs[0];
    tab.back_stack = vec!["C:/a".into(), search()];
    tab.forward_stack = vec![search(), "C:/b".into()];
    let after = restored(&state);
    let tab = after.find_pane(&pane).unwrap().active_tab();
    assert_eq!(tab.back_stack, ["C:/a"]);
    assert_eq!(tab.forward_stack, ["C:/b"]);
}

#[test]
fn a_closed_search_is_not_reopened_and_its_copy_searches_nothing() {
    let mut state = WorkspaceState::new();
    let pane = state.active_pane_id.clone();
    state.add_tab(&pane, search(), true);
    state.close_tab_id(&pane, 1);
    assert!(state.closed_tabs.is_empty());
    // Closing the only tab leaves a folder, not the same search again.
    state.find_pane_mut(&pane).unwrap().tabs[0].path = search();
    state.close_tab_id(&pane, 0);
    assert!(!is_duplicates_path(
        &state.find_pane(&pane).unwrap().tabs[0].path
    ));
}
