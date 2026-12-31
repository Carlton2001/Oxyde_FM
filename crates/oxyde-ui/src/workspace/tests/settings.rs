use super::*;
use crate::workspace::TabLoadStatus;

fn workspace() -> WorkspaceState {
    // From the process counter: a fixed `tab-0` is the settings tab's own id when this
    // test runs first.
    let pane = PaneState::new(TabState::new(new_tab_id(), "C:/".into()));
    WorkspaceState {
        active_pane_id: pane.id.clone(),
        layout: LayoutNode::Pane(Box::new(pane)),
        expanded_paths: Default::default(),
        sidebar_items: Vec::new(),
        closed_tabs: Default::default(),
        chooser_places: None,
    }
}

fn last_pane(layout: &LayoutNode) -> &PaneState {
    match layout {
        LayoutNode::Pane(pane) => pane,
        LayoutNode::Split { children, .. } => last_pane(children.last().unwrap()),
    }
}

#[test]
fn settings_open_right_of_every_pane_at_their_share_and_keep_the_active_pane() {
    let mut state = workspace();
    let explorer = state.active_pane_id.clone();
    let viewer = state.add_viewer().unwrap();
    let settings = state.add_settings(0.25).unwrap();
    assert_eq!(state.active_pane_id, explorer);
    assert_eq!(last_pane(&state.layout).active_tab().id, settings);
    let LayoutNode::Split {
        children, weights, ..
    } = &state.layout
    else {
        panic!("a row of panes");
    };
    assert_eq!(children.len(), 3);
    let total: f32 = weights.iter().sum();
    assert!((weights[2] / total - 0.25).abs() < 1e-4);
    assert!(state.add_settings(0.25).is_none());
    assert!(state.pane_of_tab(&viewer).is_some());
}

#[test]
fn a_viewer_or_a_panel_opened_later_stays_left_of_the_settings() {
    let mut state = workspace();
    let settings = state.add_settings(0.25).unwrap();
    state.add_viewer().unwrap();
    state.add_panel_right().unwrap();
    assert_eq!(last_pane(&state.layout).active_tab().id, settings);
}

#[test]
fn settings_wrap_a_vertical_layout_into_a_row() {
    let mut state = workspace();
    let explorer = state.active_pane_id.clone();
    state.add_tab(&explorer, "D:/".into(), true);
    state.split_tab_to_axis(&explorer, 1, &explorer, LayoutAxis::Vertical, true);
    state.add_settings(0.2).unwrap();
    let LayoutNode::Split {
        axis: LayoutAxis::Horizontal,
        children,
        ..
    } = &state.layout
    else {
        panic!("a row of panes");
    };
    assert!(matches!(
        children[0],
        LayoutNode::Split {
            axis: LayoutAxis::Vertical,
            ..
        }
    ));
}

#[test]
fn settings_are_a_tool_kept_apart_from_locations() {
    let mut state = workspace();
    let explorer = state.active_pane_id.clone();
    let settings = state.add_settings(0.3).unwrap();
    let pane = state.pane_of_tab(&settings).unwrap();
    assert!(state.is_tool_pane(&pane));
    assert!(state.can_close_tabs_of(&pane));
    assert!(!state.can_close_tabs_of(&explorer));
    assert!(!state.can_merge_tab(&pane, 0, &explorer));
    assert!(!state.can_merge_tab(&explorer, 0, &pane));
    assert!(!state.can_detach_tab(&pane, 0));
    state.add_tab(&pane, "D:/".into(), true);
    assert_eq!(state.find_pane(&pane).unwrap().tabs.len(), 1);
    state.close_tab_id(&pane, 0);
    assert!(state.settings_tab_id().is_none());
    assert!(state.reopen_closed_tab().is_none());
}

#[test]
fn settings_survive_session_restore_once() {
    let mut state = workspace();
    let settings = state.add_settings(0.3).unwrap();
    let saved = state.saved_snapshot(260.0);
    let (restored, _) = WorkspaceState::from_saved_snapshot(saved).unwrap();
    assert!(!restored.is_tool_pane(&restored.active_pane_id));
    let tab = last_pane(&restored.layout).active_tab();
    assert_eq!(tab.id, settings);
    assert!(tab.is_settings());
    assert!(matches!(tab.load_status, TabLoadStatus::Ready));
}
