//! Native GPUI dispatch plus the real background file-operation pipeline.
use super::*;
use crate::app::FileDropTargetExt;
use crate::i18n::Message;
use std::{cell::RefCell, rc::Rc, time::Duration};

struct DropProbe {
    app: Entity<OxydeApp>,
    target: String,
}
impl Render for DropProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .external_file_drop(self.app.clone(), self.target.clone())
    }
}

#[::core::prelude::v1::test]
#[ignore = "Opens a native GPUI window; run explicitly in isolation"]
fn native_external_multiselection_copies_then_moves_once() {
    let _ = env_logger::builder().is_test(true).try_init();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().to_path_buf();
    let source = base.join("source");
    std::fs::create_dir(&source).unwrap();
    for name in ["one.txt", "école.txt"] {
        std::fs::write(source.join(name), name).unwrap();
    }
    for name in ["copy", "move"] {
        std::fs::create_dir(base.join(name)).unwrap();
    }
    let failures = Rc::new(RefCell::new(Vec::new()));
    let result = failures.clone();
    gpui_platform::application()
        .with_assets(crate::assets::EmbeddedAssetSource::new())
        .run(move |cx| {
            crate::assets::EmbeddedAssetSource::new()
                .load_fonts(cx)
                .unwrap();
            cx.set_global(crate::theme::OxydeTheme::for_id(
                crate::theme::ThemeId::from_id("dark"),
            ));
            cx.set_global(crate::i18n::I18n::default());
            cx.set_global(crate::format::DateFormatPreference(Default::default()));
            let app =
                cx.new(|cx| OxydeApp::new(Default::default(), None, false, Default::default(), cx));
            app.update(cx, |app, cx| app.handle = Some(cx.entity()));
            let handle = cx
                .open_window(
                    WindowOptions {
                        show: true,
                        focus: false,
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Point::default(),
                            size(px(320.0), px(160.0)),
                        ))),
                        ..Default::default()
                    },
                    |_, cx| {
                        cx.new(|_| DropProbe {
                            app,
                            target: String::new(),
                        })
                    },
                )
                .unwrap();
            cx.spawn(async move |cx| {
                for (directory, control, shift) in [("copy", true, false), ("move", false, true)] {
                    let paths = ["one.txt", "école.txt"]
                        .into_iter()
                        .map(|name| source.join(name).to_string_lossy().into_owned())
                        .collect::<Vec<_>>();
                    let target = base.join(directory).to_string_lossy().into_owned();
                    let actual = AnyWindowHandle::from(handle)
                        .update(cx, |root, window, cx| {
                            let probe = root.downcast::<DropProbe>().unwrap();
                            let app = probe.update(cx, |probe, _| {
                                probe.target = target;
                                probe.app.clone()
                            });
                            window.refresh();
                            window.draw(cx).clear(cx);
                            let position = [40, 40];
                            let make = |phase| NativeFileDrop {
                                phase,
                                paths: paths.clone(),
                                position,
                                control,
                                shift,
                                secondary: false,
                                can_copy: true,
                                can_move: true,
                                can_link: true,
                                streamed: None,
                                virtual_files: false,
                            };
                            receive(&app, make(FileDropPhase::Enter), window, cx);
                            receive(&app, make(FileDropPhase::Over), window, cx);
                            receive(&app, make(FileDropPhase::Drop), window, cx)
                        })
                        .unwrap();
                    let expected = if control {
                        FileDropEffect::Copy
                    } else {
                        FileDropEffect::Move
                    };
                    if actual != expected {
                        result.borrow_mut().push(format!(
                            "{directory}: expected {expected:?}, got {actual:?}"
                        ));
                    }
                    let mut completed = false;
                    for _ in 0..400 {
                        let base = base.clone();
                        completed = tokio::task::spawn_blocking(move || {
                            ["one.txt", "école.txt"].iter().all(|name| {
                                std::fs::read_to_string(base.join(directory).join(name))
                                    .ok()
                                    .as_deref()
                                    == Some(*name)
                                    && base.join("source").join(name).exists() == control
                            })
                        })
                        .await
                        .unwrap();
                        if completed {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                    if !completed {
                        let diagnostic = handle
                            .update(cx, |probe, _, cx| {
                                let app = probe.app.read(cx);
                                format!(
                                    "notice={:?}; pending={}; operations={:?}",
                                    app.file_operation_notice,
                                    app.pending_file_operations.len(),
                                    app.file_ops
                                        .list_operations()
                                        .iter()
                                        .map(|op| (&op.status, &op.sources, &op.destination))
                                        .collect::<Vec<_>>()
                                )
                            })
                            .unwrap();
                        result.borrow_mut().push(format!(
                            "{directory}: transfer did not finish correctly; {diagnostic}"
                        ));
                        break;
                    }
                    // Let a mistakenly duplicated preparation reach its conflict dialog.
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let pending = handle
                        .update(cx, |probe, _, cx| {
                            probe.app.read(cx).pending_file_operations.len()
                        })
                        .unwrap();
                    if pending != 0 {
                        result.borrow_mut().push(format!(
                            "{directory}: duplicate/conflicting operation queued"
                        ));
                    }
                }
                let _ = handle.update(cx, |_, window, cx| {
                    window.remove_window();
                    cx.quit();
                });
            })
            .detach();
        });
    assert!(
        failures.borrow().is_empty(),
        "{}",
        failures.borrow().join("\n")
    );
}

#[::core::prelude::v1::test]
#[ignore = "Opens a native GPUI window; run explicitly in isolation"]
fn native_secondary_drop_asks_then_copies_what_the_menu_chooses() {
    let _ = env_logger::builder().is_test(true).try_init();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().to_path_buf();
    std::fs::create_dir(base.join("source")).unwrap();
    std::fs::create_dir(base.join("target")).unwrap();
    std::fs::write(base.join("source").join("one.txt"), "one").unwrap();
    let failures = Rc::new(RefCell::new(Vec::new()));
    let result = failures.clone();
    gpui_platform::application()
        .with_assets(crate::assets::EmbeddedAssetSource::new())
        .run(move |cx| {
            cx.set_global(crate::theme::OxydeTheme::for_id(
                crate::theme::ThemeId::from_id("dark"),
            ));
            cx.set_global(crate::i18n::I18n::default());
            cx.set_global(crate::format::DateFormatPreference(Default::default()));
            let app =
                cx.new(|cx| OxydeApp::new(Default::default(), None, false, Default::default(), cx));
            app.update(cx, |app, cx| app.handle = Some(cx.entity()));
            let target = base.join("target").to_string_lossy().into_owned();
            let handle = cx
                .open_window(
                    WindowOptions {
                        show: true,
                        focus: false,
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Point::default(),
                            size(px(320.0), px(160.0)),
                        ))),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| DropProbe { app, target }),
                )
                .unwrap();
            let source = base.join("source").join("one.txt");
            cx.spawn(async move |cx| {
                let labels = AnyWindowHandle::from(handle)
                    .update(cx, |root, window, cx| {
                        let probe = root.downcast::<DropProbe>().unwrap();
                        let app = probe.read(cx).app.clone();
                        window.refresh();
                        window.draw(cx).clear(cx);
                        let make = |phase| NativeFileDrop {
                            phase,
                            paths: vec![source.to_string_lossy().into_owned()],
                            position: [40, 40],
                            control: false,
                            shift: false,
                            secondary: true,
                            can_copy: true,
                            can_move: true,
                            can_link: true,
                            streamed: None,
                            virtual_files: false,
                        };
                        receive(&app, make(FileDropPhase::Enter), window, cx);
                        receive(&app, make(FileDropPhase::Over), window, cx);
                        let effect = receive(&app, make(FileDropPhase::Drop), window, cx);
                        let menu = app.read(cx).context_menus.first().cloned();
                        let items = menu
                            .as_ref()
                            .and_then(|menu| menu.content.items())
                            .map(<[_]>::to_vec)
                            .unwrap_or_default();
                        let labels = items
                            .iter()
                            .map(|item| item.label.clone())
                            .collect::<Vec<_>>();
                        // The source is told nothing; the menu's Copy entry does the work.
                        if let Some(copy) = items.first() {
                            (copy.on_click)(window, cx);
                        }
                        (labels, effect)
                    })
                    .unwrap();
                let i18n = crate::i18n::I18n::default();
                let expected = [Message::DropCopyHere, Message::DropMoveHere]
                    .map(|message| i18n.text(message).to_string());
                if labels.1 != FileDropEffect::None || !labels.0.starts_with(&expected) {
                    result
                        .borrow_mut()
                        .push(format!("menu {:?}, effect {:?}", labels.0, labels.1));
                }
                let mut copied = false;
                for _ in 0..400 {
                    let copy = base.join("target").join("one.txt");
                    let original = base.join("source").join("one.txt");
                    copied = tokio::task::spawn_blocking(move || {
                        std::fs::read_to_string(copy).ok().as_deref() == Some("one")
                            && original.exists()
                    })
                    .await
                    .unwrap();
                    if copied {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(25))
                        .await;
                }
                if !copied {
                    result.borrow_mut().push("Copy here did not copy".into());
                }
                let _ = handle.update(cx, |_, window, cx| {
                    window.remove_window();
                    cx.quit();
                });
            })
            .detach();
        });
    assert!(
        failures.borrow().is_empty(),
        "{}",
        failures.borrow().join("\n")
    );
}
