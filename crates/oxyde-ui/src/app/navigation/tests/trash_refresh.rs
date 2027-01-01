use super::*;
use crate::app::headless_tests::with_app_until;

fn entry(name: &str) -> TrashEntry {
    TrashEntry {
        name: name.into(),
        path: format!("trash/{name}"),
        original_path: format!("/home/{name}"),
        deleted_time: 0,
        is_dir: false,
        size: 0,
        modified: 0,
    }
}

#[::core::prelude::v1::test]
fn a_refresh_keeps_the_selection_of_items_read_late() {
    with_app_until(|app, cx| {
        let pane = app.state.active_pane_id.clone();
        let tab = app.state.find_pane_mut(&pane).unwrap().active_tab_mut();
        tab.path = "trash://".into();
        tab.load_status = crate::workspace::TabLoadStatus::Ready;
        tab.files = std::sync::Arc::new(
            ["first", "late"]
                .map(|name| file_entry(entry(name)))
                .to_vec(),
        );
        tab.selected_paths.insert("trash/late".into());
        let id = tab.id.clone();
        app.pending_file_requests.insert(id.clone(), 1);
        let handle = cx.entity();
        let (sender, receiver) = tokio::sync::mpsc::channel(3);
        for update in [
            Update::Batch(vec![entry("first")], true),
            Update::Batch(vec![entry("late")], false),
            Update::Finished(Ok(())),
        ] {
            assert!(sender.try_send(update).is_ok());
        }
        let target = Target {
            tab_id: id,
            request_id: 1,
            pane_width: 800.0,
            reset_scroll: false,
        };
        cx.spawn(async move |_, cx| {
            follow(&handle, cx, target, receiver).await;
            handle.update(cx, |app, _| {
                let tab = app.state.find_pane(&pane).unwrap().active_tab();
                assert_eq!(tab.files.len(), 2);
                assert!(tab.selected_paths.contains("trash/late"));
                assert!(app.pending_file_requests.is_empty());
            });
        })
    });
}
