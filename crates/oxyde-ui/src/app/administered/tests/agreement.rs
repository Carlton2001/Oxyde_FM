use super::super::headless_tests::{main_window, with_app, with_app_until};
use super::*;
use crate::platform::{BatchControl, BatchOutcome, ProtectedCopy, ProtectedRemoval};
use std::sync::Weak;

struct Side;

impl Administrator for Side {
    fn create_folder(&self, _: &Path) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn create_file(&self, _: &Path, _: Option<&Path>) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn rename(&self, _: &Path, _: &Path, _: bool) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn remove_empty_folder(&self, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
    fn copy_files(&self, _: Vec<ProtectedCopy>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn remove_files(&self, _: Vec<ProtectedRemoval>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn replace_file(&self, _: &Path, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
}

fn agreement(wait: Duration, cx: &App) -> (NamingAgreement, Weak<Side>) {
    let side = Arc::new(Side);
    let alive = Arc::downgrade(&side);
    (NamingAgreement::new("made".into(), side, wait, cx), alive)
}

fn rename() -> AdministeredWork {
    AdministeredWork::Rename {
        old: "made".into(),
        new: "named".into(),
        generation: 0,
    }
}

#[::core::prelude::v1::test]
fn the_first_name_uses_the_agreement_of_the_creation_once() {
    with_app(|app, cx| {
        let window = main_window(app, 1, cx);
        app.created_as_administrator = Some(agreement(NAMING, cx).0);
        app.ask_administrator(rename(), Some(window), cx);
        assert!(app.administrator_prompts.is_empty());
        app.ask_administrator(rename(), Some(window), cx);
        assert_eq!(app.administrator_prompts.len(), 1);
    });
}

#[::core::prelude::v1::test]
fn another_window_asks_and_the_agreement_goes_with_its_own() {
    with_app(|app, cx| {
        let first = main_window(app, 1, cx);
        let second = main_window(app, 2, cx);
        let (kept, alive) = agreement(NAMING, cx);
        app.created_as_administrator = Some(kept);
        app.enter_window(first);
        app.ask_administrator(rename(), Some(first), cx);
        assert_eq!(app.administrator_prompts.len(), 1);
        assert!(alive.upgrade().is_some());
        app.forget_main_window(second);
        assert!(alive.upgrade().is_none());
        // The last window leaves its fields to the next one, but no administrator.
        let (kept, alive) = agreement(NAMING, cx);
        app.created_as_administrator = Some(kept);
        app.forget_main_window(first);
        assert!(alive.upgrade().is_none());
    });
}

#[::core::prelude::v1::test]
fn an_agreement_ends_by_itself() {
    with_app_until(|app, cx| {
        let window = main_window(app, 1, cx);
        app.created_as_administrator = Some(agreement(Duration::ZERO, cx).0);
        app.ask_administrator(rename(), Some(window), cx);
        assert_eq!(app.administrator_prompts.len(), 1);
        let (kept, alive) = agreement(Duration::from_millis(20), cx);
        app.created_as_administrator = Some(kept);
        let later = cx.background_executor().timer(Duration::from_millis(500));
        async move {
            later.await;
            assert!(alive.upgrade().is_none());
        }
    });
}

#[::core::prelude::v1::test]
fn a_restoration_declined_or_left_without_an_answer_frees_the_trash() {
    with_app(|app, cx| {
        let window = main_window(app, 1, cx);
        let work = AdministeredWork::Restore { items: Vec::new() };
        app.ask_administrator(work.clone(), Some(window), cx);
        assert!(app.trash_busy);
        app.answer_administrator(false, cx);
        assert!(!app.trash_busy);
        assert!(app.toasts.is_empty());
        app.ask_administrator(work.clone(), Some(window), cx);
        app.report_administered(work, AdministratorError::Lost("no answer".into()), cx);
        assert!(!app.trash_busy);
        let told = cx.i18n().text(Message::AdministratorLost).to_string();
        assert!(app.toasts.iter().any(|toast| toast.detail.contains(&told)));
    });
}

#[::core::prelude::v1::test]
fn a_restoration_says_what_stays_in_the_bin_and_why() {
    with_app(|app, cx| {
        let work = AdministeredWork::Restore { items: Vec::new() };
        app.trash_busy = true;
        let refused = AdministratorError::Refused("5".into());
        let left = vec![(PathBuf::from("kept.txt"), refused)];
        app.finish_administered(work, Done::Restored(2, left), Arc::new(Side), cx);
        assert!(!app.trash_busy);
        let why = cx.i18n().text(Message::AdministratorRefused).to_string();
        let [toast] = app.toasts.as_slice() else {
            panic!("one report");
        };
        assert!(toast.detail.contains("kept.txt") && toast.detail.contains(&why));
    });
}

#[::core::prelude::v1::test]
fn an_undo_that_got_no_answer_frees_the_history_and_says_so() {
    with_app(|app, cx| {
        let window = main_window(app, 1, cx);
        let work = AdministeredWork::Replay {
            entry: AdministeredEntry {
                id: "entry".into(),
                kind: oxyde_fs::models::transaction::TransactionType::Rename,
                item: "named".into(),
            },
            replay: Replay::Undo,
        };
        app.ask_administrator(work.clone(), Some(window), cx);
        assert!(app.history_operation_in_progress);
        app.report_administered(work, AdministratorError::Lost("no answer".into()), cx);
        assert!(!app.history_operation_in_progress);
        let told = cx.i18n().text(Message::AdministratorLost).to_string();
        assert!(app.toasts.iter().any(|toast| toast.detail.contains(&told)));
    });
}
