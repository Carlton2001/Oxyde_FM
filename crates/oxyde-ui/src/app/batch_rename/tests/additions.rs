//! What the list reads off the UI thread, in a hidden window.
use super::{BatchRenameWindow, Depth};
use crate::app::OxydeApp;
use gpui::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

/// Two files in a folder of their own, removed with it.
fn two_files() -> (tempfile::TempDir, [PathBuf; 2]) {
    let folder = tempfile::tempdir().unwrap();
    let files = ["a", "b"].map(|name| folder.path().join(name));
    for file in &files {
        std::fs::write(file, b"").unwrap();
    }
    (folder, files)
}

/// Runs `test` on a batch window, then the event loop until what it returns ends.
fn with_window<F: std::future::Future<Output = ()> + 'static>(
    test: impl FnOnce(WindowHandle<BatchRenameWindow>, AsyncApp) -> F + 'static,
) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    gpui_platform::application().run(move |cx| {
        cx.set_global(crate::theme::OxydeTheme::for_id(Default::default()));
        cx.set_global(crate::i18n::I18n::default());
        cx.set_global(crate::format::DateFormatPreference(Default::default()));
        let app =
            cx.new(|cx| OxydeApp::new(Default::default(), None, false, Default::default(), cx));
        let options = WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        };
        let owner = app.downgrade();
        let window = cx
            .open_window(options, |window, cx| {
                cx.new(|cx| BatchRenameWindow::new(owner, None, window, cx))
            })
            .unwrap();
        cx.spawn(async move |cx| {
            test(window, cx.clone()).await;
            drop(app);
            cx.update(|cx| cx.quit())
        })
        .detach();
    });
}

/// Waits until `ready` answers, a few seconds at most.
async fn wait<T>(
    window: WindowHandle<BatchRenameWindow>,
    cx: &mut AsyncApp,
    ready: impl Fn(&BatchRenameWindow) -> Option<T>,
) -> Option<T> {
    for _ in 0..500 {
        let found = window.update(cx, |this, _, _| ready(this));
        if let Ok(Some(found)) = found {
            return Some(found);
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    None
}

#[::core::prelude::v1::test]
#[ignore = "Requires a native GPUI renderer; run explicitly in isolation"]
fn an_addition_asked_while_another_is_read_waits_for_it() {
    let (_folder, files) = two_files();
    let listed = Rc::new(RefCell::new(None));
    let (result, given) = (listed.clone(), files.clone());
    with_window(move |window, mut cx| {
        window
            .update(&mut cx, |this, _, cx| {
                for file in given {
                    this.add(vec![file], Depth::Itself, cx);
                }
            })
            .unwrap();
        async move {
            *result.borrow_mut() = wait(window, &mut cx, |this| {
                this.adding.is_none().then(|| this.paths.to_vec())
            })
            .await;
        }
    });
    assert_eq!(listed.borrow().as_deref(), Some(&files[..]));
}

#[::core::prelude::v1::test]
#[ignore = "Requires a native GPUI renderer; run explicitly in isolation"]
fn the_examples_stay_those_of_the_row_the_cursor_came_back_to() {
    let (_folder, files) = two_files();
    let sampled = Rc::new(RefCell::new(None));
    let (result, given) = (sampled.clone(), files.to_vec());
    with_window(move |window, mut cx| {
        window
            .update(&mut cx, |this, _, cx| this.add(given, Depth::Itself, cx))
            .unwrap();
        async move {
            wait(window, &mut cx, |this| this.sample.0.clone()).await;
            let _ = window.update(&mut cx, |this, _, cx| {
                this.move_cursor(1, cx);
                this.move_cursor(0, cx);
            });
            // Past the delay and the reading of the row passed over.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            *result.borrow_mut() = window
                .update(&mut cx, |this, _, _| this.sample.0.clone())
                .ok()
                .flatten();
        }
    });
    assert_eq!(sampled.borrow().as_ref(), Some(&files[0]));
}
