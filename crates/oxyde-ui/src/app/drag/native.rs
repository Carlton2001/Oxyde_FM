//! Bridge between OLE and GPUI. Native callbacks enter GPUI only from the message loop.
mod ghost;
use super::super::{OxydeApp, ToastKind};
use super::export::Export;
use crate::i18n::Message;
use crate::platform::{
    platform, FileDragFeedback, FileDragItems, FileDropEffect, FileDropPhase, NativeFileDrop,
    PromisedFiles, PromisedOutcome,
};
use gpui::*;
use raw_window_handle::HasWindowHandle;

pub(crate) struct Outgoing {
    token: EntityId,
    paths: Vec<String>,
    /// Read with the check that `paths` are real files.
    items: FileDragItems,
    /// Members of archives among `paths`, written at a release over another application.
    export: Option<Export>,
    /// The folders among members, which Oxyde's tabs open: none is on the disk.
    folders: Vec<String>,
    pub(super) native: bool,
    /// Released over another application, its files being written for it.
    released: bool,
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
        let folders = app.listed_folders(&paths);
        app.file_drag_session = Some(Outgoing {
            token,
            paths: paths.clone(),
            items: FileDragItems::default(),
            export: None,
            folders,
            native: false,
            released: false,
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
        // Real files are offered as they are. Archive members are written only at the
        // release: never offer their virtual paths to a foreign process.
        let (real, items, export) = tokio::task::spawn_blocking(move || {
            let real = paths.iter().all(|path| {
                std::path::Path::new(path).is_absolute() && std::fs::symlink_metadata(path).is_ok()
            });
            if real {
                (true, platform().read_file_drag_items(&paths), None)
            } else {
                let member = |path: &str| {
                    super::export::named_as_member(path) && std::fs::symlink_metadata(path).is_err()
                };
                (false, FileDragItems::default(), Export::of(&paths, member))
            }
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
                    session.ready = (real || export.is_some()) && !from_trash;
                    session.items = items;
                    session.export = export;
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
        if self.refuse_while_writing(cx) {
            return;
        }
        let Some(session) = self.file_drag_session.as_ref() else {
            return;
        };
        let Ok(raw) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let token = session.token;
        let paths = session.paths.clone();
        let items = session.items.clone();
        let export = session.export.clone();
        let weak = cx.entity().downgrade();
        let owner = Window::window_handle(window);
        let asynchronous = cx.to_async();
        let callback = Box::new(move |feedback: FileDragFeedback| {
            let mut asynchronous = asynchronous.clone();
            let mut untold = Some(feedback);
            let _ = owner.update(&mut asynchronous, |_, window, cx| {
                if let Some(feedback) = untold.take() {
                    let _ = weak.update(cx, |app, cx| {
                        app.follow_file_drag(token, feedback, Some(window), cx)
                    });
                }
            });
            // Its window closed while the files were written.
            if let Some(feedback) = untold {
                let _ = weak.update(&mut asynchronous, |app, cx| {
                    app.follow_file_drag(token, feedback, None, cx)
                });
            }
        });
        let promised = export.map(|export| {
            let offered = export
                .paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let write = write_members(export, token, owner, cx.entity().downgrade(), cx.to_async());
            (
                offered,
                PromisedFiles {
                    members: paths.clone(),
                    write,
                },
            )
        });
        let (paths, promised) = match promised {
            Some((offered, promised)) => (offered, Some(promised)),
            None => (paths, None),
        };
        match platform().queue_file_drag(
            raw.as_raw(),
            paths,
            items,
            self.drag_secondary,
            promised,
            callback,
        ) {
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

/// Writes the members of `export` once released over another application.
fn write_members(
    export: Export,
    token: EntityId,
    owner: AnyWindowHandle,
    app: WeakEntity<OxydeApp>,
    mut cx: AsyncApp,
) -> Box<dyn FnOnce(std::rc::Rc<PromisedOutcome>)> {
    Box::new(move |outcome: std::rc::Rc<PromisedOutcome>| {
        let (abandoned, written) = (outcome.clone(), outcome.clone());
        let started = owner.update(&mut cx, |_, _, cx| {
            app.update(cx, |app, cx| {
                let writing = app.writing_files(token);
                app.write_export(
                    export,
                    move || {
                        if abandoned.abandoned() {
                            gpui::PromisedState::Abandoned
                        } else {
                            gpui::PromisedState::Waiting
                        }
                    },
                    move |paths| {
                        drop(writing);
                        written.finish(
                            paths
                                .iter()
                                .map(|path| path.to_string_lossy().into_owned())
                                .collect(),
                        )
                    },
                    cx,
                )
            })
        });
        if !matches!(started, Ok(Ok(()))) {
            outcome.finish(Vec::new());
        }
    })
}

impl OxydeApp {
    /// The folders among `paths`, as the tabs list them.
    fn listed_folders(&self, paths: &[String]) -> Vec<String> {
        let dragged: std::collections::HashSet<&str> = paths.iter().map(String::as_str).collect();
        let mut folders = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            for file in pane.tabs.iter().flat_map(|tab| tab.files.iter()) {
                if file.is_dir && dragged.contains(file.path.as_str()) {
                    folders.push(file.path.clone());
                }
            }
        });
        folders.sort();
        folders.dedup();
        folders
    }

    /// What the OLE session of the drag `token` tells, with its source `window` unless it
    /// closed meanwhile.
    fn follow_file_drag(
        &mut self,
        token: EntityId,
        feedback: FileDragFeedback,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self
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
        if !feedback.finished {
            if let Some(window) = window {
                ghost::set_aside(feedback.target_draws_action, cx);
                // Only the ghost shows the feedback: rendering the main window on every
                // pointer move would slow the OLE loop that moves it.
                ghost::sync(true, ghost::shown(self), window, cx);
            }
            return;
        }
        let (paths, released) = (session.paths.clone(), session.released);
        let origin = self.file_drag_origin.take();
        if let Some(window) = window {
            cx.stop_active_drag(window);
        }
        self.file_drag_session = None;
        self.finish_pointer_drag(cx);
        ghost::close(cx);
        if feedback.delete_sources {
            let tab = origin.as_ref().map(|(_, tab)| tab.clone());
            self.delete_dropped(paths, tab.as_deref(), cx);
        }
        // A drag given up brings its tab back, unless it went on to another application,
        // as long as the writing lasted.
        if feedback.cancelled && !released {
            if let Some((pane, tab)) = origin.filter(|(pane, _)| self.enter_window_of_pane(pane)) {
                if let Some(index) = self
                    .state
                    .find_pane(&pane)
                    .and_then(|pane| pane.tabs.iter().position(|item| item.id == tab))
                {
                    self.switch_tab(&pane, index, cx);
                }
            }
        }
        self.refresh_all_tabs(cx);
        cx.notify();
    }

    /// The files of the drag `token` are being written, until the lease returned is dropped.
    fn writing_files(&mut self, token: EntityId) -> std::rc::Rc<()> {
        if let Some(session) = self
            .file_drag_session
            .as_mut()
            .filter(|session| session.token == token)
        {
            session.released = true;
        }
        let lease = std::rc::Rc::new(());
        self.drag_writing = std::rc::Rc::downgrade(&lease);
        lease
    }

    /// The loop that writes the files of the previous drag takes no other: this one stays
    /// in Oxyde, which is told once.
    fn refuse_while_writing(&mut self, cx: &mut Context<Self>) -> bool {
        if self.drag_writing.upgrade().is_none() {
            return false;
        }
        if let Some(session) = &mut self.file_drag_session {
            session.ready = false;
        }
        self.toast(
            ToastKind::Info,
            Message::DragExportBusy,
            String::new(),
            0,
            cx,
        );
        cx.notify();
        true
    }

    /// For the drag of the archive members `paths`, its folders: the disk holds none.
    pub(in crate::app) fn dragged_member_folders(&self, paths: &[String]) -> Option<Vec<String>> {
        self.file_drag_session
            .as_ref()
            .filter(|session| session.native && session.export.is_some() && session.paths == paths)
            .map(|session| session.folders.clone())
    }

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

#[cfg(test)]
#[path = "tests/native.rs"]
mod session_tests;
