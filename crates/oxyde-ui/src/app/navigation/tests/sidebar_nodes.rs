use super::*;
use crate::app::headless_tests::with_app_until;

fn node(path: &str, has_subdirs: bool) -> SidebarNode {
    SidebarNode {
        name: path.into(),
        path: path.into(),
        is_hidden: false,
        is_system: false,
        has_subdirs,
    }
}

#[::core::prelude::v1::test]
fn only_the_named_subfolders_are_opened_again() {
    let nodes = [node("/build/old", false), node("/build/busy", true)];
    let named = HashSet::from(["/build/busy".to_owned()]);
    assert_eq!(
        known_arrows(&nodes, &named),
        HashMap::from([("/build/old".to_owned(), false)])
    );
}

#[::core::prelude::v1::test]
fn a_change_during_a_reading_follows_it_instead_of_replacing_it() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("child")).unwrap();
    let path = folder.path().to_string_lossy().into_owned();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        app.state.expanded_paths.insert(path.clone());
        app.reread_sidebar_folder(path.clone(), None, cx);
        let first = app.pending_sidebar_requests[&path];
        app.reread_sidebar_folder(path.clone(), None, cx);
        assert_eq!(app.pending_sidebar_requests[&path], first);
        assert!(app.sidebar_reading.follow_ups.contains_key(&path));

        let handle = cx.entity();
        cx.spawn(async move |_, cx| loop {
            let done = handle.update(cx, |app, _| {
                app.pending_sidebar_requests.is_empty()
                    && app.sidebar_reading.follow_ups.is_empty()
                    && app.places.sidebar_nodes.contains_key(&path)
            });
            if done {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        })
    });
}
