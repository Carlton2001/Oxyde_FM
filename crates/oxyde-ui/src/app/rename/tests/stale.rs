//! A rename whose field was left before it ended.
use crate::app::headless_tests::with_app_until;
use std::{cell::Cell, rc::Rc, time::Duration};

#[::core::prelude::v1::test]
fn a_rename_landing_after_its_field_was_left_is_listed() {
    let folder = tempfile::tempdir().unwrap();
    let old = folder.path().join("old.txt");
    std::fs::write(&old, b"").unwrap();
    let text = |path: &std::path::Path| path.to_string_lossy().into_owned();
    let (shown, old_path) = (text(folder.path()), text(&old));
    let listed = Rc::new(Cell::new(false));
    let seen = listed.clone();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        let pane = app.state.active_pane_id.clone();
        app.state.layout.visit_panes_mut(&mut |it| {
            if it.id == pane {
                let index = it.active_tab_index;
                it.tabs[index].path = shown.clone();
            }
        });
        // No field is open any more: what ends now is not the current attempt.
        app.execute_file_rename(old_path, "new.txt".into(), cx);
        let app_entity = cx.entity();
        cx.spawn(async move |_, cx| {
            for _ in 0..300 {
                let found = app_entity.update(cx, |app, _| {
                    let pane = app.state.find_pane(&app.state.active_pane_id);
                    pane.is_some_and(|pane| {
                        let files = &pane.active_tab().files;
                        files.iter().any(|file| file.name == "new.txt")
                    })
                });
                if found {
                    seen.set(true);
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
        })
    });
    assert!(folder.path().join("new.txt").exists());
    assert!(listed.get());
}
