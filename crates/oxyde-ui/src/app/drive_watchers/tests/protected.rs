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
fn folders_the_system_needs_stay_among_what_an_administrator_can_change() {
    // At the root of a volume or below.
    let places = if cfg!(windows) {
        [
            (r"C:\", r"C:\Windows"),
            (r"C:\Windows", r"C:\Windows\System32"),
        ]
    } else {
        [("/", "/usr"), ("/usr", "/usr/lib")]
    };
    for (root, needed) in places {
        system_folder_stays(root, needed);
    }
}

fn system_folder_stays(root: &'static str, needed: &'static str) {
    with_app(move |app, cx| {
        let pane = show(app, true, cx);
        let other = std::path::Path::new(root).join("other");
        let other = other.to_string_lossy();
        let shows = |app: &mut OxydeApp, folder: &str| {
            let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
            tab.path = folder.into();
            tab.denied_folder = Some(folder.into());
        };
        shows(app, root);
        assert!(app.refuses_changes(&pane, needed));
        assert!(!app.refuses_changes(&pane, &other));
        for (selected, locked) in [(needed, true), (&*other, false)] {
            let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
            tab.selected_paths = [selected.to_owned()].into_iter().collect();
            assert_eq!(OxydeApp::selects_system_folder(tab), locked);
        }
        // What it holds is not concerned.
        shows(app, needed);
        assert!(!app.refuses_changes(&pane, needed));
        assert!(!app.refuses_changes(&pane, &inside(needed)[0]));
    });
}

#[::core::prelude::v1::test]
fn a_deletion_says_it_is_permanent_where_the_bin_would_not_get_it() {
    for reach in [false, true] {
        with_app(move |app, cx| {
            let pane = show(app, reach, cx);
            let recycles = crate::platform::platform().administrator_recycles();
            assert_eq!(app.pane_delete_is_permanent(&pane), reach && !recycles);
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
fn what_goes_from_an_archive_to_a_protected_folder_is_copied() {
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
        // Even with Shift: an administrator takes nothing out of the archive.
        app.drag_modifier_copy = Some(false);
        for (target, copied) in [(sub, true), (closed, true), (mine, false)] {
            assert!(!app.note_drag_target(&member, target, cx));
            app.update_drag_copy_mode(cx);
            assert_eq!(app.drag_copy_mode, copied, "{target}");
            assert_eq!(app.stays_in_archive(&member, target), copied);
        }
        // The archive itself is a file.
        let archive = [archive.to_string_lossy().into_owned()];
        assert!(!app.note_drag_target(&archive, sub, cx));
        assert!(!app.stays_in_archive(&archive, sub));
    });
}
