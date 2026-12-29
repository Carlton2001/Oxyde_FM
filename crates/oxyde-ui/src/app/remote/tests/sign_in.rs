use super::*;
use crate::i18n::I18n;

#[::core::prelude::v1::test]
fn the_server_name_reaches_the_system_dialog_without_isolation_marks() {
    let (title, message) = system_dialog_texts(&I18n::default(), "nas");
    assert!(!title.is_empty());
    assert!(message.ends_with("nas"), "{message:?}");
}

/// Runs `test` on an app of its own, without a window.
fn with_app(test: impl FnOnce(&mut OxydeApp, &mut Context<OxydeApp>) + 'static) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let ran = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = ran.clone();
    gpui_platform::headless().run(move |cx| {
        cx.set_global(I18n::default());
        let app =
            cx.new(|cx| OxydeApp::new(Default::default(), None, false, Default::default(), cx));
        app.update(cx, test);
        done.set(true);
        // From within the loop: Linux loses a quit asked before it starts.
        cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
    });
    assert!(ran.get());
}

fn shown_tab(app: &OxydeApp) -> String {
    let pane = app.state.find_pane(&app.state.active_pane_id).unwrap();
    pane.active_tab().id.clone()
}

#[::core::prelude::v1::test]
fn a_closed_tab_gives_up_its_sign_in() {
    with_app(|app, cx| {
        let kept = Arc::new(AtomicBool::new(false));
        let gone = Arc::new(AtomicBool::new(false));
        let open = shown_tab(app);
        app.remote_connections.insert(open, (1, kept.clone()));
        app.remote_connections
            .insert("closed".into(), (2, gone.clone()));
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
