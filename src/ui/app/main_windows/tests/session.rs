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

#[test]
fn copied_profile_keeps_preview_settings_focus_and_navigation_on_reopen() {
    use oxyde_config::models::ConfigManager;
    // The pre-extraction profile uses the saved JSON names, independently of
    // the current serializer. Exercise a copy, never the active configuration.
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("previous.json");
    let copy = folder.path().join("config.json");
    let profile = serde_json::json!({
        "show_previews": false, "show_grid_thumbnails": true, "media_volume": 37,
        "session": {"active": 0, "windows": [{"workspace": {
            "active_pane_id": "left", "sidebar_width": 310,
            "layout": {"kind": "pane", "id": "left", "active_tab_index": 1,
                "tabs": [{"id": "a", "path": "C:/first"},
                         {"id": "b", "path": "C:/now", "back_stack": ["C:/before"],
                          "forward_stack": ["C:/after"]}]}
        }}]}
    });
    let bytes = serde_json::to_vec(&profile).unwrap();
    std::fs::write(&original, &bytes).unwrap();
    std::fs::copy(&original, &copy).unwrap();
    for _ in 0..2 {
        let mut config = ConfigManager::read_from_path(&copy).unwrap();
        assert!(!config.show_previews && config.show_grid_thumbnails);
        assert_eq!(config.media_volume, 37);
        let (windows, active) = restore(&config);
        assert_eq!((windows.len(), active), (1, 0));
        let window = &windows[active];
        assert_eq!(window.sidebar_width, 310.0);
        assert_eq!(window.state.active_pane_id, "left");
        let tab = window.state.find_pane("left").unwrap().active_tab();
        assert_eq!(tab.path, "C:/now");
        assert_eq!(tab.back_stack, ["C:/before"]);
        assert_eq!(tab.forward_stack, ["C:/after"]);
        config.session = Some(
            serde_json::to_value(SavedSession {
                active,
                windows: vec![SavedWindow {
                    placement: window.placement,
                    workspace: window.state.saved_snapshot(window.sidebar_width),
                }],
            })
            .unwrap(),
        );
        ConfigManager::write_to_path(&copy, &config).unwrap();
    }
    assert_eq!(std::fs::read(original).unwrap(), bytes);
}
