use super::super::headless_tests::with_app;
use super::*;
use crate::i18n::I18n;

#[::core::prelude::v1::test]
fn the_server_name_reaches_the_system_dialog_without_isolation_marks() {
    let (title, message) = system_dialog_texts(&I18n::default(), "nas");
    assert!(!title.is_empty());
    assert!(message.ends_with("nas"), "{message:?}");
}

fn shown_tab(app: &OxydeApp) -> String {
    let pane = app.state.find_pane(&app.state.active_pane_id).unwrap();
    pane.active_tab().id.clone()
}

fn connection(request: u64, cancel: &Arc<AtomicBool>, uri: &str) -> Connection {
    Connection {
        request,
        cancel: cancel.clone(),
        uri: uri.into(),
    }
}

#[::core::prelude::v1::test]
fn a_refresh_leaves_a_sign_in_under_way() {
    with_app(|app, cx| {
        app.handle = Some(cx.entity());
        let id = shown_tab(app);
        app.tab_mut(&id).unwrap().path = "sftp://nas/backup".into();
        let cancel = Arc::new(AtomicBool::new(false));
        let pending = connection(1, &cancel, "sftp://nas/backup");
        app.remote_connections.insert(id.clone(), pending);
        app.pending_file_requests.insert(id.clone(), 1);
        app.refresh_all_tabs(cx);
        assert!(!cancel.load(Ordering::Acquire));
        assert_eq!(app.pending_file_requests[&id], 1);
        assert!(app.remote_connections.contains_key(&id));
    });
}

#[::core::prelude::v1::test]
fn a_closed_tab_gives_up_its_sign_in() {
    with_app(|app, cx| {
        let kept = Arc::new(AtomicBool::new(false));
        let gone = Arc::new(AtomicBool::new(false));
        let open = shown_tab(app);
        app.remote_connections
            .insert(open, connection(1, &kept, "sftp://nas"));
        app.remote_connections
            .insert("closed".into(), connection(2, &gone, "sftp://nas"));
        app.reconcile_watchers(cx);
        assert!(gone.load(Ordering::Acquire));
        assert!(!kept.load(Ordering::Acquire));
        assert_eq!(app.remote_connections.len(), 1);
    });
}

/// Only Windows signs in after a refused listing.
#[cfg(windows)]
#[::core::prelude::v1::test]
fn the_refresh_of_an_empty_folder_on_screen_asks_nothing() {
    use crate::workspace::TabLoadStatus;
    with_app(|app, cx| {
        let path = r"\\nas\data";
        let id = shown_tab(app);
        let tab = app.tab_mut(&id).unwrap();
        tab.path = path.into();
        tab.load_status = TabLoadStatus::Ready;
        let refusal = oxyde_core::models::CommandError::IoError("(os error 1326)".into());
        let asked = app.sign_in_after_refusal(&id, path, &refusal, false, Default::default(), cx);
        assert!(!asked);
        assert!(matches!(
            app.tab_mut(&id).unwrap().load_status,
            TabLoadStatus::Ready
        ));
    });
}
