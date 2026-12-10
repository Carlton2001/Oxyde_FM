use super::*;

fn placement(x: f32) -> WindowPlacement {
    WindowPlacement {
        x,
        y: 40.0,
        width: 900.0,
        height: 600.0,
        maximized: false,
    }
}

fn workspace() -> SavedWorkspace {
    WorkspaceState::new().saved_snapshot(300.0)
}

#[test]
fn the_single_window_saved_before_comes_back_with_its_place() {
    let saved = workspace();
    let pane = saved.active_pane_id.clone();
    let config = AppConfig {
        workspace_state: Some(serde_json::to_value(&saved).unwrap()),
        window_placement: Some(placement(10.0)),
        ..AppConfig::default()
    };
    let (windows, active) = restore(&config);
    assert_eq!(windows.len(), 1);
    assert_eq!(active, 0);
    assert_eq!(windows[0].state.active_pane_id, pane);
    assert_eq!(windows[0].sidebar_width, 300.0);
    assert_eq!(windows[0].placement, Some(placement(10.0)));
}

#[test]
fn a_saved_session_reopens_every_window_and_the_active_one() {
    let session = SavedSession {
        windows: vec![
            SavedWindow {
                placement: Some(placement(10.0)),
                workspace: workspace(),
            },
            SavedWindow {
                placement: Some(placement(400.0)),
                workspace: workspace(),
            },
        ],
        active: 1,
    };
    let config = AppConfig {
        session: Some(serde_json::to_value(&session).unwrap()),
        // Left by an older Oxyde: the session wins.
        workspace_state: Some(serde_json::to_value(workspace()).unwrap()),
        ..AppConfig::default()
    };
    let (windows, active) = restore(&config);
    assert_eq!(windows.len(), 2);
    assert_eq!(active, 1);
    assert_eq!(windows[1].placement, Some(placement(400.0)));
    assert_ne!(
        windows[0].state.active_pane_id,
        windows[1].state.active_pane_id
    );
}

#[test]
fn a_window_repeating_another_ones_panes_is_left_out() {
    let saved = workspace();
    let copy = serde_json::from_value(serde_json::to_value(&saved).unwrap()).unwrap();
    let session = SavedSession {
        windows: vec![
            SavedWindow {
                placement: None,
                workspace: saved,
            },
            SavedWindow {
                placement: None,
                workspace: copy,
            },
            SavedWindow {
                placement: Some(placement(400.0)),
                workspace: workspace(),
            },
        ],
        active: 2,
    };
    let config = AppConfig {
        session: Some(serde_json::to_value(&session).unwrap()),
        ..AppConfig::default()
    };
    let (windows, active) = restore(&config);
    assert_eq!(windows.len(), 2);
    assert_eq!(active, 1);
    assert_eq!(windows[1].placement, Some(placement(400.0)));
}

#[test]
fn an_unreadable_session_falls_back_to_the_older_fields_or_a_new_window() {
    let config = AppConfig {
        session: Some(serde_json::json!({"windows": "none"})),
        window_placement: Some(placement(10.0)),
        ..AppConfig::default()
    };
    let (windows, active) = restore(&config);
    assert_eq!(windows.len(), 1);
    assert_eq!(active, 0);
    assert_eq!(windows[0].placement, Some(placement(10.0)));
    assert_eq!(windows[0].sidebar_width, 260.0);
}

fn saved(x: f32) -> SavedWindow {
    SavedWindow {
        placement: Some(placement(x)),
        workspace: workspace(),
    }
}

fn placements(windows: &[SavedWindow]) -> Vec<Option<WindowPlacement>> {
    windows.iter().map(|window| window.placement).collect()
}

#[test]
fn windows_closed_one_soon_after_the_other_close_with_the_last() {
    let start = Instant::now();
    let mut closing = ClosingWindows::default();
    closing.note(start, saved(10.0));
    closing.note(start + Duration::from_millis(400), saved(20.0));
    let together = closing.take_together(start + Duration::from_millis(1300));
    assert_eq!(
        placements(&together),
        vec![Some(placement(10.0)), Some(placement(20.0))]
    );
    assert!(closing
        .take_together(start + Duration::from_millis(1300))
        .is_empty());
}

#[test]
fn a_window_closed_long_before_leaves_the_session() {
    let start = Instant::now();
    let mut closing = ClosingWindows::default();
    closing.note(start, saved(10.0));
    closing.note(start + Duration::from_secs(5), saved(20.0));
    let together = closing.take_together(start + Duration::from_millis(5200));
    assert_eq!(placements(&together), vec![Some(placement(20.0))]);

    closing.note(start, saved(30.0));
    assert!(closing
        .take_together(start + Duration::from_secs(3))
        .is_empty());
}
