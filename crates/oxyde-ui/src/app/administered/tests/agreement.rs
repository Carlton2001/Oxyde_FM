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
    let place = Place::new(&std::env::temp_dir()).unwrap();
    let agreement = NamingAgreement::new("made".into(), place, side, wait, cx);
    (agreement, alive)
}

fn rename() -> AdministeredWork {
    AdministeredWork::Rename {
        old: "made".into(),
        new: "named".into(),
        place: Place::new(&std::env::temp_dir()).unwrap(),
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

/// What its path goes through leads elsewhere since the creation.
#[::core::prelude::v1::test]
fn the_first_name_is_asked_about_in_another_folder() {
    with_app(|app, cx| {
        let window = main_window(app, 1, cx);
        app.created_as_administrator = Some(agreement(NAMING, cx).0);
        let elsewhere = tempfile::tempdir().unwrap();
        let mut work = rename();
        if let AdministeredWork::Rename { place, .. } = &mut work {
            *place = Place::new(elsewhere.path()).unwrap();
        }
        app.ask_administrator(work, Some(window), cx);
        assert_eq!(app.administrator_prompts.len(), 1);
    });
}

/// `Side` fails the test if it is asked for anything.
#[::core::prelude::v1::test]
fn nothing_is_done_in_another_folder_than_the_one_asked_about() {
    let root = tempfile::tempdir().unwrap();
    let [first, second, way] = ["first", "second", "way"].map(|name| root.path().join(name));
    let lead = |leads: &Path| {
        #[cfg(windows)]
        {
            let _ = std::fs::remove_dir(&way);
            crate::platform::windows_reparse_tests::junction(&way, leads);
        }
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&way);
            std::os::unix::fs::symlink(leads, &way).unwrap();
        }
    };
    for folder in [&first, &second] {
        std::fs::create_dir(folder).unwrap();
        std::fs::write(folder.join("a"), "a").unwrap();
    }
    lead(&first);
    let place = Place::new(&way).unwrap();
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let request = LinkRequest {
        target: first.join("a"),
        folder: way.clone(),
        label: None,
        place: Some(place.clone()),
    };
    let entry = AdministeredEntry {
        id: "entry".into(),
        kind: oxyde_fs::models::transaction::TransactionType::NewFolder,
        item: way.join("again"),
        places: vec![place.clone()],
    };
    lead(&second);
    let history = oxyde_fs::models::HistoryManager::new();
    for work in [
        AdministeredWork::Rename {
            old: text(way.join("a")),
            new: text(way.join("b")),
            place: place.clone(),
            generation: 0,
        },
        AdministeredWork::Create {
            tab_id: String::new(),
            folder: text(way.clone()),
            place,
            item: NewItem::Folder,
        },
        AdministeredWork::Replay {
            entry,
            replay: Replay::Redo,
        },
    ] {
        let done = work.perform(&Side, &history, Language::English);
        assert!(matches!(
            done.err(),
            Some(AdministratorError::Failed(error))
                if error.kind() == std::io::ErrorKind::NotFound
        ));
    }
    let links = super::super::new_link::make(&[request], Language::English, Some(&Side));
    let links = links.ok().unwrap();
    assert!(links.made.is_empty() && links.failure.is_some());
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

/// The items of an administrator who restores up to the one before `gone`, `refused` left out.
fn stopped(gone: usize, refused: usize) -> Result<(usize, Vec<PathBuf>), AdministratorError> {
    let items: Vec<usize> = (0..5).collect();
    let path = |item: &usize| PathBuf::from(item.to_string());
    let done = put_back(&items, &path, &|item| match *item {
        item if item == refused => Err(AdministratorError::Refused("5".into())),
        item if item == gone => Err(AdministratorError::Lost("no answer".into())),
        item if item > gone => panic!("asked again"),
        _ => Ok(()),
    })?;
    let Done::Restored(restored, failures) = done else {
        panic!("a restoration");
    };
    if gone < items.len() {
        assert!(matches!(failures[0].1, AdministratorError::Lost(_)));
    }
    let left = failures.into_iter().map(|(path, _)| path).collect();
    Ok((restored, left))
}

/// What the notice shown lists.
fn unrestored(app: &OxydeApp) -> trash_settings::Unrestored {
    let (message, detail) = app.file_operation_notice.as_ref().unwrap();
    assert_eq!(*message, Message::TrashRestoreSummary);
    trash_settings::Unrestored::from_detail(detail).unwrap()
}

#[::core::prelude::v1::test]
fn a_restoration_stopped_midway_says_what_is_back() {
    let left = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    // The reason the last ones were not reached comes first.
    assert_eq!(stopped(3, 1).unwrap(), (2, left(&["3", "1", "4"])));
    assert_eq!(stopped(4, 9).unwrap(), (4, left(&["4"])));
    assert_eq!(stopped(9, 1).unwrap(), (4, left(&["1"])));
    // Nothing is back.
    for refused in [0, 9] {
        let error = stopped(if refused == 0 { 1 } else { 0 }, refused).unwrap_err();
        assert!(matches!(error, AdministratorError::Lost(_)));
    }
    with_app(|app, cx| {
        let work = AdministeredWork::Restore { items: Vec::new() };
        let gone = AdministratorError::Lost("no answer".into());
        let left = vec![(PathBuf::from("kept.txt"), gone)];
        app.finish_administered(work, Done::Restored(2, left), Arc::new(Side), cx);
        let why = cx.i18n().text(Message::AdministratorLost).to_string();
        let left = unrestored(app);
        assert_eq!(left.items, [("kept.txt".to_string(), why)]);
        assert_eq!((left.restored, left.failed, left.stopped), (2, 1, true));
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
        assert!(app.toasts.is_empty() && app.queued_notices.is_empty());
        let left = unrestored(app);
        assert_eq!(left.items, [("kept.txt".to_string(), why)]);
        assert_eq!((left.restored, left.failed, left.stopped), (2, 1, false));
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
                places: Vec::new(),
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
