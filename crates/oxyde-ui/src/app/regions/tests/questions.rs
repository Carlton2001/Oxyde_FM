use super::super::headless_tests::{main_window, with_app};
use super::*;
use oxyde_fs::systems::file_ops::{FileOpType, OpStatus};

fn operation(id: &str, status: OpStatus, asking: bool) -> OperationProgress {
    OperationProgress {
        id: id.into(),
        op_type: FileOpType::Copy,
        status,
        total_bytes: 0,
        processed_bytes: 0,
        total_files: 0,
        processed_files: 0,
        verification: Default::default(),
        asking,
        deleted_for_good: false,
        preparing: false,
    }
}

#[::core::prelude::v1::test]
fn the_questions_come_after_the_files_in_their_order() {
    with_app(|app, _| {
        let without = app.regions(Vec::new());
        assert!(matches!(without.last(), Some(Region::Files(_))));
        let mut with = app.regions(vec!["a".into(), "b".into()]);
        let questions = with.split_off(without.len());
        assert_eq!(with, without);
        assert_eq!(
            questions,
            [Region::Question("a".into()), Region::Question("b".into())]
        );
    });
}

#[::core::prelude::v1::test]
fn the_settings_come_where_their_pane_is_after_the_files() {
    with_app(|app, _| {
        app.state.add_settings(0.25).unwrap();
        let regions = app.regions(Vec::new());
        assert_eq!(regions.last(), Some(&Region::Settings));
        assert!(matches!(regions[regions.len() - 2], Region::Files(_)));
    });
}

#[::core::prelude::v1::test]
fn only_what_waits_in_this_window_is_a_stop() {
    with_app(|app, cx| {
        let here = main_window(app, 7, cx);
        let elsewhere = main_window(app, 8, cx);
        app.enter_window(here);
        app.operation_windows.insert("here".into(), Some(here));
        app.operation_windows
            .insert("elsewhere".into(), Some(elsewhere));
        app.operation_windows.insert("going on".into(), Some(here));
        app.operation_windows.insert("paused".into(), Some(here));
        let operations = vec![
            operation("elsewhere", OpStatus::Running, true),
            operation("going on", OpStatus::Running, false),
            operation("paused", OpStatus::Paused, true),
            operation("here", OpStatus::Running, true),
        ];
        assert_eq!(app.waiting_here(operations), ["here"]);
    });
}

#[::core::prelude::v1::test]
fn the_keyboard_leaves_a_question_that_waits_no_more() {
    with_app(|app, _| {
        app.regions.question_of = Some("a".into());
        assert!(!app.question_left(&["b".into(), "a".into()]));
        // Answered, while another one still waits.
        assert!(app.question_left(&["b".into()]));
        assert!(app.question_left(&[]));
    });
}
