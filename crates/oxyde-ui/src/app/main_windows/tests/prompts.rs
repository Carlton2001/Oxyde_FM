use super::super::headless_tests::{main_window, with_app};
use super::*;
use crate::components::backdrop;

#[::core::prelude::v1::test]
fn a_prompt_works_with_the_fields_of_the_window_it_locks() {
    with_app(|app, cx| {
        let (first, second) = (main_window(app, 1, cx), main_window(app, 2, cx));
        app.editing_path = Some("typed in the second".into());
        app.rename_pending = true;
        app.archive_creation = Some((Vec::new(), "zip".into()));
        let prompt = WindowId::from(3);
        backdrop::attach(prompt, second);
        // The user goes to the first window, then the prompt is drawn again.
        app.main_window_activated(first);
        app.follow_scope(Some(first));
        assert!(app.editing_path.is_none() && !app.rename_pending);
        assert!(app.archive_creation.is_none());
        app.follow_scope(Some(prompt));
        assert_eq!(app.current_window, Some(second));
        assert_eq!(app.editing_path.as_deref(), Some("typed in the second"));
        assert!(app.rename_pending && app.archive_creation.is_some());
        backdrop::detach(prompt);
        app.follow_scope(Some(prompt));
        assert_eq!(app.current_window, Some(first));
    });
}
