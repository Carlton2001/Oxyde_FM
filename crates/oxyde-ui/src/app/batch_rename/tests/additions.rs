//! Additions asked while another is read, in a hidden window.
use super::{BatchRenameWindow, Depth};
use crate::app::OxydeApp;
use gpui::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[::core::prelude::v1::test]
#[ignore = "Requires a native GPUI renderer; run explicitly in isolation"]
fn an_addition_asked_while_another_is_read_waits_for_it() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let folder = tempfile::tempdir().unwrap();
    let files = ["a", "b"].map(|name| folder.path().join(name));
    for file in &files {
        std::fs::write(file, b"").unwrap();
    }
    let listed = Rc::new(RefCell::new(Vec::new()));
    let (result, given) = (listed.clone(), files.clone());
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
        window
            .update(cx, |this, _, cx| {
                for file in given {
                    this.add(vec![file], Depth::Itself, cx);
                }
            })
            .unwrap();
        cx.spawn(async move |cx| {
            for _ in 0..500 {
                let read = window.update(cx, |this, _, _| {
                    this.adding.is_none().then(|| this.paths.to_vec())
                });
                if let Ok(Some(paths)) = read {
                    *result.borrow_mut() = paths;
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            drop(app);
            cx.update(|cx| cx.quit())
        })
        .detach();
    });
    assert_eq!(*listed.borrow(), files);
}
