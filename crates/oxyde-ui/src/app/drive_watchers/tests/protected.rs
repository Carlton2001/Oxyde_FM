use super::super::headless_tests::{main_window, with_app};
use super::*;
use std::collections::HashSet;
use std::sync::Arc;

#[cfg(target_os = "windows")]
const PLACES: [&str; 4] = [
    r"C:\Closed",
    r"C:\Closed\Sub",
    r"C:\Closed\Never",
    r"C:\Mine",
];
#[cfg(not(target_os = "windows"))]
const PLACES: [&str; 4] = ["/closed", "/closed/Sub", "/closed/Never", "/mine"];

fn inside(folder: &str) -> Vec<String> {
    let file = std::path::Path::new(folder).join("file");
    vec![file.to_string_lossy().into_owned()]
}

/// A tab shows a protected folder, whose subfolder `Never` no administrator can write either.
fn show(app: &mut OxydeApp, reach: bool, cx: &mut Context<OxydeApp>) -> String {
    let [closed, sub, never, _] = PLACES;
    main_window(app, 1, cx);
    let pane = app.state.active_pane_id.clone();
    let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
    tab.path = closed.into();
    tab.denied_folder = Some(closed.into());
    tab.administrator_reach = reach;
    tab.denied_subfolders = Arc::new([sub, never].map(String::from).into());
    let reachable = reach.then(|| sub.to_owned());
    tab.reachable_subfolders = Arc::new(reachable.into_iter().collect::<HashSet<_>>());
    pane
}

#[::core::prelude::v1::test]
fn paste_and_cut_come_back_only_where_an_administrator_can_be_asked() {
    for reach in [false, true] {
        with_app(move |app, cx| {
            let pane = show(app, reach, cx);
            let [closed, sub, never, mine] = PLACES;
            let refused = [closed, sub, never, mine].map(|folder| app.refuses_writes(folder));
            assert_eq!(refused, [!reach, !reach, true, false]);
            assert_eq!(app.needs_administrator(sub), reach);
            assert_eq!(app.refuses_changes(&pane, &inside(closed)[0]), !reach);
        });
    }
}

#[::core::prelude::v1::test]
fn a_drag_out_of_a_protected_folder_moves_only_when_asked_to() {
    with_app(|app, cx| {
        show(app, true, cx);
        let [closed, sub, never, mine] = PLACES;
        assert!(!app.note_drag_target(&inside(closed), mine, cx));
        assert!(app.drag_copy_mode && !app.drag_source_read_only);
        app.drag_modifier_copy = Some(false);
        app.update_drag_copy_mode(cx);
        assert!(!app.drag_copy_mode);
        // Not even with Shift where an administrator could not remove it.
        app.note_drag_target(&inside(never), mine, cx);
        assert!(app.drag_copy_mode);
        app.finish_pointer_drag(cx);
        app.drag_modifier_copy = None;
        // Into it, a drag moves as anywhere else on the volume.
        assert!(!app.note_drag_target(&inside(mine), sub, cx));
        assert!(!app.drag_copy_mode);
        assert!(app.note_drag_target(&inside(mine), never, cx));
    });
}

#[::core::prelude::v1::test]
fn a_protected_folder_takes_nothing_from_an_archive() {
    with_app(|app, cx| {
        show(app, true, cx);
        let [closed, sub, _, mine] = PLACES;
        let archive = std::path::Path::new(mine).join("a.zip");
        let mut tab = crate::workspace::TabState::new(
            "archive".into(),
            archive.to_string_lossy().into_owned(),
        );
        tab.archive_root = Some(archive.clone());
        let pane = app.state.active_pane_id.clone();
        app.state.find_pane_mut(&pane).unwrap().tabs.push(tab);
        let member = inside(&archive.to_string_lossy());
        assert!(app.note_drag_target(&member, sub, cx));
        assert!(app.note_drag_target(&member, closed, cx));
        assert!(!app.note_drag_target(&member, mine, cx));
        // The archive itself is a file.
        assert!(!app.note_drag_target(&[archive.to_string_lossy().into_owned()], sub, cx));
    });
}
