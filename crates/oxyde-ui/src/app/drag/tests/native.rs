//! The OLE session of a drag outlives its release while files are written for it.
use super::*;
use crate::app::headless_tests::{main_window, with_app};

fn session(app: &mut OxydeApp, token: u64, paths: &[&str]) -> EntityId {
    let token = EntityId::from(token);
    app.file_drag_session = Some(Outgoing {
        token,
        paths: paths.iter().map(|path| path.to_string()).collect(),
        items: FileDragItems::default(),
        export: Export::of(&[r"C:\packed.zip\docs".into()], |_| true),
        folders: vec![r"C:\packed.zip\docs".into()],
        native: true,
        released: false,
        ready: true,
        outside: true,
        effect: FileDropEffect::None,
    });
    token
}

fn cancelled() -> FileDragFeedback {
    FileDragFeedback {
        effect: FileDropEffect::None,
        dismiss_preview: true,
        finished: true,
        cancelled: true,
        delete_sources: false,
        target_draws_action: false,
    }
}

#[::core::prelude::v1::test]
fn the_session_ends_once_its_window_is_closed() {
    with_app(|app, cx| {
        let token = session(app, 1, &[r"C:\packed.zip\docs"]);
        app.follow_file_drag(token, cancelled(), None, cx);
        assert!(app.file_drag_session.is_none());
    });
}

#[::core::prelude::v1::test]
fn a_drag_cancelled_once_released_does_not_bring_its_tab_back() {
    with_app(|app, cx| {
        main_window(app, 1, cx);
        let pane = app.state.active_pane_id.clone();
        app.add_tab(&pane, r"C:\".into(), false, cx);
        let tabs: Vec<String> = app
            .state
            .find_pane(&pane)
            .unwrap()
            .tabs
            .iter()
            .map(|tab| tab.id.clone())
            .collect();
        let active = |app: &OxydeApp| app.state.find_pane(&pane).unwrap().active_tab_index;
        for (release, expected) in [(true, 1), (false, 0)] {
            app.switch_tab(&pane, 1, cx);
            let token = session(app, 2, &[r"C:\packed.zip\docs"]);
            app.file_drag_origin = Some((pane.clone(), tabs[0].clone()));
            if release {
                drop(app.writing_files(token));
            }
            app.follow_file_drag(token, cancelled(), None, cx);
            assert_eq!(active(app), expected, "released: {release}");
        }
    });
}

#[::core::prelude::v1::test]
fn a_drag_tried_during_the_writing_is_refused_and_told_once() {
    with_app(|app, cx| {
        let token = session(app, 1, &[r"C:\packed.zip\docs"]);
        assert!(!app.refuse_while_writing(cx));
        let writing = app.writing_files(token);
        session(app, 2, &[r"C:\plain.txt"]);
        assert!(app.refuse_while_writing(cx));
        assert!(!app.file_drag_session.as_ref().unwrap().ready);
        assert_eq!(app.toasts.len(), 1);
        drop(writing);
        assert!(!app.refuse_while_writing(cx));
    });
}

#[::core::prelude::v1::test]
fn another_drag_is_not_given_the_folders_of_the_session() {
    with_app(|app, _| {
        session(app, 1, &[r"C:\packed.zip\docs"]);
        let own = [String::from(r"C:\packed.zip\docs")];
        assert!(app.dragged_member_folders(&own).is_some());
        assert!(app.dragged_member_folders(&[r"C:\other".into()]).is_none());
    });
}
