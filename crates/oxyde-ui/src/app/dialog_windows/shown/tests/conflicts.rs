use super::super::super::headless_tests::with_app;
use super::super::super::{PendingFileOperation, PendingTarget};
use super::*;

fn ask(app: &mut OxydeApp, asked: Instant) {
    let pending = PendingFileOperation {
        paths: Vec::new(),
        target: PendingTarget::Folder("folder".into()),
        is_move: false,
        conflicts: Vec::new(),
        dialog: Default::default(),
        runtime: tokio::runtime::Handle::current(),
        staging: None,
        window: None,
        id: 0,
        opens_by_itself: false,
    };
    app.ask_about_conflicts(pending, asked);
}

fn first(app: &OxydeApp) -> (Question, bool) {
    DialogKind::Conflict.question(app).unwrap()
}

#[::core::prelude::v1::test]
fn conflicts_open_by_themselves_after_a_long_check_or_other_conflicts() {
    with_app(|app, cx| {
        ask(app, Instant::now());
        assert!(!first(app).1);
        ask(app, Instant::now());
        app.cancel_pending_file_operation(cx);
        assert!(first(app).1);
        app.cancel_pending_file_operation(cx);
        ask(app, Instant::now() - Duration::from_secs(1));
        assert!(first(app).1);
    });
}

#[::core::prelude::v1::test]
fn a_notice_of_another_window_asks_for_its_own() {
    use crate::app::headless_tests::main_window;
    use crate::i18n::Message;
    with_app(|app, cx| {
        let [first, second] = [1, 2].map(|id| main_window(app, id, cx));
        for window in [first, first, second] {
            app.reporting_from(Some(window), |app| {
                app.report_notice((Message::TransferFailed, String::new()), None)
            });
        }
        let shown = DialogKind::Notice.request(app);
        app.dismiss_notice();
        assert_eq!(DialogKind::Notice.request(app), shown);
        app.dismiss_notice();
        assert_ne!(DialogKind::Notice.request(app), shown);
    });
}

#[::core::prelude::v1::test]
fn closing_a_window_drops_the_conflicts_it_shows() {
    with_app(|app, cx| {
        ask(app, Instant::now());
        ask(app, Instant::now());
        let (shown, _) = first(app);
        app.cancel_question(&shown, cx);
        assert_ne!(first(app).0, shown);
        // Dropped already: the others stay.
        app.cancel_question(&shown, cx);
        assert_eq!(app.pending_file_operations.len(), 1);
    });
}
