use super::traversals::StartingWatchers;
use crate::app::headless_tests::with_app;
use crate::app::search::{QuickSearchState, SearchCancellation};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn releasing_a_drive_stops_its_measurements_and_keeps_the_button_on() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_string_lossy().into_owned();
    with_app(move |app, cx| {
        let tab = app.state.active_tab_mut().unwrap();
        tab.path = root.clone();
        tab.show_size_histogram = true;
        let flag = Arc::new(AtomicBool::new(false));
        tab.folder_sizes.cancellation = Some(flag.clone());

        let busy = app.stop_traversals_on(&root, cx);
        assert!(flag.load(Ordering::Relaxed));
        // Only the measurement, which the test stands for, still holds it.
        assert_eq!((busy.len(), busy[0].strong_count()), (1, 1));
        drop(flag);
        assert_eq!(busy[0].strong_count(), 0);
        assert!(app.state.active_tab_mut().unwrap().show_size_histogram);
    });
}

#[test]
fn releasing_a_drive_waits_for_the_searches_it_stops() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_string_lossy().into_owned();
    with_app(move |app, cx| {
        let flag = Arc::new(AtomicBool::new(false));
        app.state.active_tab_mut().unwrap().quick_search = Some(QuickSearchState {
            root: root.clone(),
            running: true,
            cancellation: Arc::new(SearchCancellation(flag.clone())),
            ..Default::default()
        });

        let busy = app.stop_traversals_on(&root, cx);
        assert!(flag.load(Ordering::Relaxed));
        assert_eq!((busy.len(), busy[0].strong_count()), (1, 1));
        let tab = app.state.active_tab_mut().unwrap();
        let search = tab.quick_search.as_ref().unwrap();
        assert!(search.stopped && search.cancellation.0.load(Ordering::Relaxed));
    });
}

#[test]
fn releasing_a_drive_waits_for_the_watches_being_set_up_on_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
    let mut starting = StartingWatchers::default();
    let (here, _elsewhere) = (
        starting.begin(&path("drive/folder")),
        starting.begin(&path("other")),
    );
    let busy = starting.on_drive(&path("drive"));
    assert_eq!((busy.len(), busy[0].strong_count()), (1, 1));
    drop(here);
    assert_eq!(busy[0].strong_count(), 0);
}
