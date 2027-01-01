use super::DirectoryWatcher;
use crate::app::headless_tests::with_app;
use crate::workspace::{TabLoadStatus, TabState};

#[test]
fn hidden_tabs_are_listed_once_shown_unless_nothing_watches_them() {
    let folder = tempfile::tempdir().unwrap();
    let watched = folder.path().to_string_lossy().into_owned();
    with_app(move |app, cx| {
        app.handle = Some(cx.entity());
        let pane = app.state.active_pane_id.clone();
        let tabs = &mut app.state.find_pane_mut(&pane).unwrap().tabs;
        for (id, path, listed) in [
            ("unlisted", "sftp://nas/backup", false),
            ("watched", watched.as_str(), true),
            ("unwatched", "/nowhere/unwatched", true),
        ] {
            let mut tab = TabState::new(id.into(), path.into());
            if listed {
                tab.load_status = TabLoadStatus::Ready;
            }
            tabs.push(tab);
        }
        let watcher =
            DirectoryWatcher::create(&watched, None, false, app.watcher_changes.clone()).unwrap();
        app._path_watchers.insert(watched.clone(), watcher);

        app.refresh_all_tabs(cx);
        assert!(!app.pending_file_requests.contains_key("unlisted"));
        assert!(!app.pending_file_requests.contains_key("watched"));
        assert!(app.pending_file_requests.contains_key("unwatched"));
        assert!(app.remote_connections.is_empty());

        app.switch_tab(&pane, 2, cx);
        assert!(app.pending_file_requests.contains_key("watched"));
        assert!(!app.state.find_tab_mut("watched").unwrap().stale);

        // A tab uncovered by closing the shown one is listed as well.
        app.pending_file_requests.clear();
        app.switch_tab(&pane, 0, cx);
        app.state.find_tab_mut("watched").unwrap().stale = true;
        app.state.find_pane_mut(&pane).unwrap().active_tab_index = 2;
        app.load_unlisted_tabs(cx);
        assert!(app.pending_file_requests.contains_key("watched"));
    });
}
