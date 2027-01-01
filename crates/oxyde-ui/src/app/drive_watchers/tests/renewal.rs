use super::DirectoryWatcher;
use crate::app::headless_tests::with_app;
use std::time::{Duration, Instant};

#[test]
fn a_watched_folder_made_again_is_watched_again() {
    let folder = tempfile::tempdir().unwrap();
    let watched = folder.path().join("dist");
    std::fs::create_dir(&watched).unwrap();
    let path = watched.to_string_lossy().into_owned();
    with_app(move |app, cx| {
        let changes = app.watcher_changes.clone();
        let watcher = DirectoryWatcher::create(&path, None, false, changes.clone()).unwrap();
        app._path_watchers.insert(path.clone(), watcher);
        std::fs::remove_dir(&watched).unwrap();
        std::fs::create_dir(&watched).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        let gone = loop {
            let mut queue = changes.lock().unwrap();
            if queue.get(&path).is_some_and(|change| change.root_gone) {
                break std::mem::take(&mut *queue);
            }
            drop(queue);
            assert!(Instant::now() < deadline, "the removal was not reported");
            std::thread::sleep(Duration::from_millis(20));
        };
        app.renew_gone_watchers(&gone, cx);
        assert!(!app._path_watchers.contains_key(&path));
        assert!(app.watchers_to_relist.contains(&path));

        // Once watched again, the folder is listed again.
        app.watch_renewed(&path, true);
        assert!(changes.lock().unwrap()[&path].is_listing());
        assert!(app.gone_folders.is_empty());
    });
}

#[test]
fn watches_released_for_a_drive_operation_list_their_folders_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_string_lossy().into_owned();
    with_app(move |app, _| {
        let changes = app.watcher_changes.clone();
        let watcher = DirectoryWatcher::create(&path, None, false, changes.clone()).unwrap();
        app._path_watchers.insert(path.clone(), watcher);
        let released = app.take_all_watchers();
        assert!(released.contains_key(&path));
        app.watch_renewed(&path, true);
        assert!(changes.lock().unwrap()[&path].is_listing());
    });
}
