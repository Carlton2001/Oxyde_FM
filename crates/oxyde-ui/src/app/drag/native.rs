//! Bridge between OLE and GPUI. Native callbacks enter GPUI only from the message loop.
mod ghost;
use super::super::OxydeApp;
use crate::platform::{platform, FileDragItems, FileDropEffect, FileDropPhase, NativeFileDrop};
use gpui::*;
use raw_window_handle::HasWindowHandle;

pub(crate) struct Outgoing {
    token: EntityId,
    paths: Vec<String>,
    /// Read with the check that `paths` are real files.
    items: FileDragItems,
    pub(super) native: bool,
    ready: bool,
    outside: bool,
    effect: FileDropEffect,
}

pub(super) fn has_ghost(cx: &App) -> bool {
    ghost::is_open(cx)
}

pub(super) fn begin(
    paths: Vec<String>,
    is_dir: bool,
    from_trash: bool,
    app: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<super::FileDragPreview>,
) {
    let token = cx.entity().entity_id();
    app.update(cx, |app, _| {
        app.file_drag_session = Some(Outgoing {
            token,
            paths: paths.clone(),
            items: FileDragItems::default(),
            native: false,
            ready: false,
            outside: false,
            effect: FileDropEffect::None,
        })
    });
    let weak = app.downgrade();
    cx.on_release(move |_, cx| {
        let _ = weak.update(cx, |app, cx| {
            if app
                .file_drag_session
                .as_ref()
                .is_some_and(|session| session.token == token && !session.native)
            {
                app.file_drag_session = None;
                ghost::close(cx);
            }
        });
    })
    .detach();
    ghost::open(token, paths.clone(), is_dir, app.downgrade(), window, cx);
    let owner = Window::window_handle(window);
    cx.spawn(async move |_, cx| {
        // Real files only. Archive members need materialization before they can
        // be offered to a foreign process; never export their virtual paths.
        let (real, items) = tokio::task::spawn_blocking(move || {
            let real = paths.iter().all(|path| {
                std::path::Path::new(path).is_absolute() && std::fs::symlink_metadata(path).is_ok()
            });
            let items = if real {
                platform().read_file_drag_items(&paths)
            } else {
                FileDragItems::default()
            };
            (real, items)
        })
        .await
        .unwrap_or_default();
        let _ = owner.update(cx, |_, window, cx| {
            app.update(cx, |app, cx| {
                if let Some(session) = app
                    .file_drag_session
                    .as_mut()
                    .filter(|session| session.token == token)
                {
                    // Other applications would take a trashed item's content without
                    // its record: Explorer moves it out of the Recycle Bin.
                    session.ready = real && !from_trash;
                    session.items = items;
                    app.promote_file_drag(window, cx);
                }
            })
        });
    })
    .detach();
}

impl OxydeApp {
    pub(crate) fn install_file_drag(app: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let Ok(raw) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let owner = Window::window_handle(window);
        let weak = app.downgrade();
        let asynchronous = cx.to_async();
        let callback = Box::new(move |event: NativeFileDrop| {
            let mut asynchronous = asynchronous.clone();
            owner
                .update(&mut asynchronous, |_, window, cx| {
                    let Some(app) = weak.upgrade() else {
                        return FileDropEffect::None;
                    };
                    receive(&app, event, window, cx)
                })
                .unwrap_or(FileDropEffect::None)
        });
        if let Err(error) = platform().install_file_drop_target(raw.as_raw(), callback) {
            log::warn!("Cannot install native file drop target: {error}");
        }
    }

    pub(in crate::app) fn promote_file_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_drag_session.is_none() {
            return;
        }
        let raw = HasWindowHandle::window_handle(window)
            .ok()
            .map(|raw| raw.as_raw());
        let outside = !Bounds::new(Point::default(), window.viewport_size())
            .contains(&window.mouse_position())
            || !window.is_window_active()
            || raw.is_some_and(|raw| platform().file_drag_pointer_outside(raw));
        if let Some(session) = &mut self.file_drag_session {
            session.outside = outside;
        }
        ghost::sync(
            self.file_drag_session
                .as_ref()
                .is_some_and(|session| session.native),
            ghost::shown(self),
            window,
            cx,
        );
        let Some(session) = self.file_drag_session.as_ref() else {
            return;
        };
        if session.native || !session.ready || !cx.has_active_drag() {
            return;
        }
        if !outside {
            return;
        }
        let Ok(raw) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let token = session.token;
        let paths = session.paths.clone();
        let items = session.items.clone();
        let weak = cx.entity().downgrade();
        let owner = Window::window_handle(window);
        let asynchronous = cx.to_async();
        let callback = Box::new(move |feedback: crate::platform::FileDragFeedback| {
            let mut asynchronous = asynchronous.clone();
            let _ = owner.update(&mut asynchronous, |_, window, cx| {
                let _ = weak.update(cx, |app, cx| {
                    let Some(session) = app
                        .file_drag_session
                        .as_mut()
                        .filter(|session| session.token == token)
                    else {
                        return;
                    };
                    session.effect = feedback.effect;
                    if feedback.dismiss_preview {
                        ghost::close(cx);
                    }
                    if feedback.finished {
                        let paths = session.paths.clone();
                        let origin = app.file_drag_origin.take();
                        cx.stop_active_drag(window);
                        app.file_drag_session = None;
                        app.finish_pointer_drag(cx);
                        ghost::close(cx);
                        if feedback.delete_sources {
                            let tab = origin.as_ref().map(|(_, tab)| tab.clone());
                            app.delete_dropped(paths, tab.as_deref(), cx);
                        }
                        if feedback.cancelled {
                            if let Some((pane, tab)) =
                                origin.filter(|(pane, _)| app.enter_window_of_pane(pane))
                            {
                                if let Some(index) = app.state.find_pane(&pane).and_then(|pane| {
                                    pane.tabs.iter().position(|item| item.id == tab)
                                }) {
                                    app.switch_tab(&pane, index, cx);
                                }
                            }
                        }
                        app.refresh_all_tabs(cx);
                        cx.notify();
                    } else {
                        ghost::set_aside(feedback.target_draws_action, cx);
                        // Only the ghost shows the feedback: rendering the main window
                        // on every pointer move would slow the OLE loop that moves it.
                        ghost::sync(true, ghost::shown(app), window, cx);
                    }
                });
            });
        });
        match platform().queue_file_drag(raw.as_raw(), paths, items, self.drag_secondary, callback)
        {
            Ok(()) => {
                self.file_drag_session.as_mut().unwrap().native = true;
                // The native target now owns all releases, including re-entry.
                // Keeping the internal drag would permit a second transfer.
                cx.stop_active_drag(window);
                ghost::sync(true, ghost::shown(self), window, cx);
            }
            Err(error) => log::warn!("Cannot start native file drag: {error}"),
        }
    }
}

impl OxydeApp {
    /// Over a tab strip GPUI draws the tab being dragged; off the strips a ghost window
    /// takes over, with the same look and held at the same point, which goes on where
    /// GPUI cannot draw, outside `window`. There, with the pointer at `position`, the
    /// ghost tells under the tab's name what releasing it would do.
    pub(in crate::app) fn follow_tab_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging_tab.is_some() && !self.drags_own_tab() {
            // Passed on from the window it comes from, which follows it.
            return;
        }
        let Some((preview, grip)) = self
            .tab_drag_ghost
            .clone()
            .filter(|_| self.dragging_tab.is_some() && cx.has_active_drag())
        else {
            ghost::close_tab(cx);
            return;
        };
        let outside = !Bounds::new(Point::default(), window.viewport_size()).contains(&position)
            || HasWindowHandle::window_handle(window)
                .is_ok_and(|raw| platform().file_drag_pointer_outside(raw.as_raw()));
        let action = outside.then(|| self.outside_tab_drop(position, window, cx));
        if self.tab_drag_action != action {
            self.tab_drag_action = action;
            cx.notify();
        }
        // A strip of this window or, passed on, of another holds the tab.
        let redraw = if self.drop_target_pane.is_some() {
            ghost::hide_tab(cx)
        } else if ghost::shows_tab(cx) {
            ghost::show_tab(ghost::Shown::Tab(action), window, cx)
        } else {
            ghost::open_tab(preview, grip, false, cx.entity().downgrade(), window, cx);
            false
        };
        if redraw {
            cx.notify();
        }
    }

    /// Opens, hidden, the ghost of the tab just lifted from its strip: creating a window
    /// stops drawing for a moment, better spent now than once the tab is under way.
    pub(in crate::app) fn prepare_tab_ghost(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some((preview, grip)) = self.tab_drag_ghost.clone() {
            ghost::open_tab(preview, grip, true, cx.entity().downgrade(), window, cx);
        }
    }
}

fn receive(
    app: &Entity<OxydeApp>,
    mut event: NativeFileDrop,
    window: &mut Window,
    cx: &mut App,
) -> FileDropEffect {
    if event.phase == FileDropPhase::Leave {
        window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
        app.update(cx, |app, cx| {
            app.external_drop = Default::default();
            if app.end_program_drag() {
                cx.notify();
            }
        });
        return FileDropEffect::None;
    }
    let scale = window.scale_factor().max(0.1);
    let position = point(
        px(event.position[0] as f32 / scale),
        px(event.position[1] as f32 / scale),
    );
    let modifiers = Modifiers {
        control: event.control,
        shift: event.shift,
        ..Default::default()
    };
    app.update(cx, |app, _| {
        if event.phase == FileDropPhase::Enter {
            app.external_drop = Default::default();
        }
        app.external_drop.effect = FileDropEffect::None;
        app.external_drop.can_copy = event.can_copy;
        app.external_drop.can_move = event.can_move;
        app.external_drop.can_link = event.can_link;
        app.external_drop.secondary = event.secondary;
        if event.phase == FileDropPhase::Enter {
            app.external_drop.submitted = false;
            app.external_drop.virtual_files = event.virtual_files;
        }
    });
    if event.phase == FileDropPhase::Enter {
        let paths = ExternalPaths(
            event
                .paths
                .into_iter()
                .map(std::path::PathBuf::from)
                .collect(),
        );
        window.dispatch_event(
            FileDropEvent::Entered { position, paths }.to_platform_input(),
            cx,
        );
    }
    let button = if event.secondary {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    // FileDropEvent's synthesized mouse events carry default modifiers in GPUI.
    // Dispatch actual OLE modifiers, including at the final release.
    window.dispatch_event(
        MouseMoveEvent {
            position,
            pressed_button: Some(button),
            modifiers,
        }
        .to_platform_input(),
        cx,
    );
    if event.phase == FileDropPhase::Drop {
        let streamed = event.streamed.take();
        app.update(cx, |app, _| app.external_drop.streamed = streamed);
        window.dispatch_event(
            MouseUpEvent {
                position,
                button,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        let effect = app.read(cx).external_drop.effect;
        let submitted = app.read(cx).external_drop.submitted;
        // Not taken by a target: dropping it tells the source nothing was copied.
        app.update(cx, |app, _| app.external_drop.streamed.take());
        cx.stop_active_drag(window);
        app.update(cx, |app, cx| app.finish_pointer_drag(cx));
        if submitted {
            effect
        } else {
            FileDropEffect::None
        }
    } else {
        app.read(cx).external_drop.effect
    }
}

pub(crate) fn close(cx: &mut App) {
    ghost::close(cx);
}

#[cfg(test)]
#[path = "tests/native_transfer.rs"]
mod tests;
