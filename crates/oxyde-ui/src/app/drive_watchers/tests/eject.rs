use crate::app::headless_tests::with_app;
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

        let flags = app.stop_traversals_on(&root, cx);
        assert!(flag.load(Ordering::Relaxed));
        assert!(Arc::ptr_eq(&flags[0], &flag));
        assert!(app.state.active_tab_mut().unwrap().show_size_histogram);
    });
}
