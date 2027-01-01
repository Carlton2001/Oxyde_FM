use super::Source;
use oxyde_platform_api::models::FileEntry;
use std::sync::Arc;

fn entries(names: &[&str]) -> Arc<Vec<FileEntry>> {
    Arc::new(
        names
            .iter()
            .map(|name| FileEntry {
                name: (*name).into(),
                path: (*name).into(),
                ..Default::default()
            })
            .collect(),
    )
}

#[test]
fn multiple_selection_shows_first_file_in_explorer_order() {
    let source = Source {
        tab: "source".into(),
        selected: Arc::new(["c".into(), "a".into()].into()),
        files: entries(&["a", "b", "c"]),
        ..Default::default()
    };
    assert_eq!(
        source.resolve().file.map(|file| file.path).as_deref(),
        Some("a")
    );
}

#[test]
fn multiple_selection_prefers_the_focused_file() {
    let source = Source {
        selected: Arc::new(["c".into(), "a".into()].into()),
        focus: Some("c".into()),
        files: entries(&["a", "b", "c"]),
        ..Default::default()
    };
    assert_eq!(
        source.resolve().file.map(|file| file.path).as_deref(),
        Some("c")
    );
}

#[test]
fn neighbors_skip_other_media_kinds() {
    let source = Source {
        selected: Arc::new(["b.png".into()].into()),
        files: entries(&["a.jpg", "clip.mp4", "notes.txt", "b.png", "c.mp4", "d.gif"]),
        ..Default::default()
    };
    let resolved = source.resolve();
    assert_eq!(resolved.previous.as_deref(), Some("a.jpg"));
    assert_eq!(resolved.next.as_deref(), Some("d.gif"));
    let text = Source {
        selected: Arc::new(["notes.txt".into()].into()),
        ..source
    };
    let resolved = text.resolve();
    assert!(resolved.previous.is_none() && resolved.next.is_none());
}

#[test]
fn empty_selection_does_not_retain_a_removed_file() {
    let source = Source {
        files: Arc::new(vec![FileEntry {
            path: "removed".into(),
            ..Default::default()
        }]),
        ..Default::default()
    };
    assert!(source.resolve().file.is_none());
}

#[test]
fn source_revision_distinguishes_replacements_with_the_same_file_list() {
    let source = Source {
        tab: "explorer".into(),
        selected: Arc::new(["first".into()].into()),
        stamp: 0,
        focus: None,
        files: Arc::new(vec![FileEntry {
            path: "first".into(),
            ..Default::default()
        }]),
        listing: Default::default(),
    };
    let captured = source.clone();
    let latest = Source {
        selected: Arc::new(["second".into()].into()),
        ..source
    };
    assert!(!latest.same_revision(&captured));
    assert!(latest.same_revision(&latest.clone()));
}

#[test]
fn a_viewer_in_each_window_follows_its_own() {
    use crate::app::headless_tests::{main_window, with_app};
    with_app(|app, cx| {
        let first = main_window(app, 1, cx);
        let first_viewer = app.state.add_viewer().unwrap();
        main_window(app, 2, cx);
        // A single docked Viewer follows whichever window is used.
        assert!(std::ptr::eq(
            app.viewer_source_state(&first_viewer, "").unwrap(),
            &app.state
        ));
        let second_viewer = app.state.add_viewer().unwrap();
        app.sync_viewers(cx);
        let follows = |app: &crate::app::OxydeApp, viewer: &str| {
            let state = app.viewer_source_state(viewer, "").unwrap();
            state.viewer_tab_id().unwrap()
        };
        assert_eq!(follows(app, &second_viewer), second_viewer);
        assert_eq!(follows(app, &first_viewer), first_viewer);
        app.enter_window(first);
        assert_eq!(follows(app, &second_viewer), second_viewer);
        assert_eq!(follows(app, &first_viewer), first_viewer);
    });
}

#[test]
fn an_unchanged_selection_stamp_reuses_the_captured_paths() {
    use crate::app::headless_tests::{main_window, with_app};
    with_app(|app, cx| {
        main_window(app, 1, cx);
        let pane = app.state.active_pane_id.clone();
        let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
        tab.selected_paths.insert("a".into());
        let first = Source::capture(app, &Source::default());
        // The stamp alone answers: these paths are not compared.
        let previous = Source {
            selected: Arc::new(["other".into()].into()),
            ..first.clone()
        };
        let next = Source::capture(app, &previous);
        assert!(Arc::ptr_eq(&next.selected, &previous.selected));
        let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
        tab.selected_paths.insert("b".into());
        let changed = Source::capture(app, &first);
        assert_ne!(changed.stamp, first.stamp);
        assert_eq!(changed.selected.len(), 2);
    });
}
