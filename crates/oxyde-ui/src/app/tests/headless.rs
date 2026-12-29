//! An app of its own, without a real window.
use super::*;
use gpui::WindowHandle;

/// Runs `test`, then the event loop until what it returns ends.
pub(super) fn with_app_until<F: std::future::Future<Output = ()> + 'static>(
    test: impl FnOnce(&mut OxydeApp, &mut Context<OxydeApp>) -> F + 'static,
) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let ran = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = ran.clone();
    gpui_platform::headless().run(move |cx| {
        cx.set_global(crate::i18n::I18n::default());
        let app =
            cx.new(|cx| OxydeApp::new(Default::default(), None, false, Default::default(), cx));
        let end = app.update(cx, test);
        // From within the loop: Linux loses a quit asked before it starts.
        cx.spawn(async move |cx| {
            end.await;
            done.set(true);
            drop(app);
            cx.update(|cx| cx.quit())
        })
        .detach();
    });
    assert!(ran.get());
}

pub(super) fn with_app(test: impl FnOnce(&mut OxydeApp, &mut Context<OxydeApp>) + 'static) {
    with_app_until(|app, cx| {
        test(app, cx);
        std::future::ready(())
    });
}

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
    }
}

/// Counts as a main window, showing a new tab, whose fields `app` has from now on.
pub(super) fn main_window(app: &mut OxydeApp, id: u64, cx: &mut Context<OxydeApp>) -> WindowId {
    let id = WindowId::from(id);
    let state = crate::workspace::WorkspaceState::new();
    let fields = main_windows::WindowFields::new(state, 200.0, false, None, cx);
    let window = WindowHandle::<Nothing>::new(id).into();
    app.add_main_window(window, Some(fields), false, cx);
    id
}
