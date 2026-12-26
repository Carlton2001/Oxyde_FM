//! Main windows open at startup, for another launch, or when Oxyde started for the file
//! chooser portal and a launch then asks for folders. Closing one leaves the others;
//! closing the last ends Oxyde, unless a file chooser still waits for its answer: the
//! application asking keeps it open.
use super::super::OxydeApp;
use super::WindowFields;
use crate::workspace::WorkspaceState;
use gpui::*;
use oxyde_config::models::config::WindowPlacement;

/// Oxyde ends with its last window, as GPUI ends by default, once no application waits
/// for a file from it: a dialog Oxyde handed to the system's portal has no window here.
pub fn end_with_last_window(cx: &mut App) {
    if cfg!(target_os = "windows") {
        return;
    }
    cx.set_quit_mode(QuitMode::Explicit);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            end_when_unused(cx);
        }
    })
    .detach();
}

/// Ends Oxyde once it has no window and answers no application.
pub fn end_when_unused(cx: &mut App) {
    cx.spawn(async move |cx| {
        while crate::platform::platform().answering_file_chooser() {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
        }
        cx.update(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        });
    })
    .detach();
}

/// How long the secondary windows get to fade out before the main window closes: the
/// compositor fades a closing window, and the main window fading over them would show
/// them through it.
const SECONDARY_FADE: std::time::Duration = std::time::Duration::from_millis(200);

/// Closes every window that belongs to the main one; true when a secondary window
/// was open, which the main window then waits for (`remove_main_window`).
pub(crate) fn close_secondary_windows(cx: &mut App) -> bool {
    #[cfg(target_os = "windows")]
    crate::app::close_file_drag(cx);
    crate::components::tooltip::hover::close_native_windows(cx);
    crate::components::popup::close_all(cx);
    // Dialogs sit above the main window: they fade out in view either way.
    crate::app::close_dialog_windows(cx);
    // Every close runs; `|` does not stop at the first window found.
    crate::app::duplicates::close_duplicate_windows(cx)
        | crate::app::batch_rename::close_windows(cx)
        | crate::components::operations::close_operations_windows(cx)
        | crate::app::advanced_search::close_advanced_search_windows(cx)
        | crate::app::theme_window::close_theme_windows(cx)
        | crate::app::viewer::close_viewer_windows(cx)
        | crate::app::properties::close_properties_windows(cx)
}

/// Removes the main window once the secondary windows closed with it have faded out.
pub(crate) fn remove_main_window(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SECONDARY_FADE).await;
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

impl OxydeApp {
    /// What only a browsing Oxyde needs: folder watching, the shown tabs' listings and
    /// the update check. Once per process, before the first main window.
    pub(crate) fn start_browsing(&mut self, cx: &mut Context<Self>) {
        if self.browsing {
            return;
        }
        self.browsing = true;
        self.refresh_new_menu_catalog(cx);
        self.start_watcher_task(cx);
        self.reconcile_watchers(cx);
        // The tabs shown only: the others list when chosen, so that a remote one
        // connects, or asks for credentials, only when the user goes there.
        self.refresh_all(cx);
        self.schedule_update_check(cx);
        self.warm_pinned_shell_entries(cx);
    }

    /// What the sidebar shows and a file chooser shares: the drives, the volumes to mount
    /// and the quick access folders, followed from the first window on, the chooser's
    /// included when Oxyde started for it.
    pub(crate) fn follow_places(&mut self, cx: &mut Context<Self>) {
        if self._drive_refresh_task.is_none() {
            self.start_drive_refresh_task(cx);
        }
        if self.shell_features_task.is_none() {
            self.start_shell_features_task(cx);
        }
    }
}

/// Opens the main windows the session saved, the first on the tabs `app` holds, and
/// returns the one active last, brought forward. GPUI draws each before returning: call
/// it outside any update of `app`. When the first cannot open, the user is told and
/// Oxyde ends.
pub fn open(app: Entity<OxydeApp>, cx: &mut App) -> Option<AnyWindowHandle> {
    let placement = app.read(cx).windowless_placement();
    let first = match open_with(app.clone(), None, placement, cx) {
        Ok(first) => first,
        Err(error) => {
            report_unopened(error, cx);
            return None;
        }
    };
    let (pending, active) = app.update(cx, |app, _| app.take_pending_windows());
    // One slot per saved window, so `active` names the same one when another fails.
    let mut windows = vec![Some(first)];
    for fields in pending {
        let placement = fields.window_placement;
        windows.push(open_with(app.clone(), Some(fields), placement, cx).ok());
    }
    let active = windows.get(active).copied().flatten().unwrap_or(first);
    if windows.iter().flatten().count() > 1 {
        let _ = active.update(cx, |_, window, _| window.activate_window());
    }
    Some(active)
}

/// Tells that no main window could open, then ends Oxyde unless one opened meanwhile, for
/// another launch, or a file chooser still needs it.
fn report_unopened(error: String, cx: &mut App) {
    let advice = cx
        .global::<crate::i18n::I18n>()
        .text(crate::i18n::Message::WindowUnavailable);
    let message = format!("{advice}\n\n{error}");
    // Off the interface thread, whose windows and tasks a native message box would run
    // inside this call. Ending from a task too: on Linux, starting the event loop forgets
    // an earlier quit.
    let shown = cx.background_executor().spawn(async move {
        crate::platform::platform().show_startup_error("Oxyde", &message);
    });
    cx.spawn(async move |cx| {
        shown.await;
        cx.update(end_when_unused);
    })
    .detach();
}

/// Opens another main window on `state`, at `placement`, or else below and right of
/// the active one.
pub(crate) fn open_new(
    app: Entity<OxydeApp>,
    state: WorkspaceState,
    placement: Option<WindowPlacement>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let (active, sidebar_width) = {
        let app = app.read(cx);
        (app.active_browsing_window(), app.sidebar_width)
    };
    let placement = placement.or_else(|| {
        active
            .and_then(|active| {
                active
                    .update(cx, |_, window, _| crate::window_geometry::capture(window))
                    .ok()
                    .flatten()
            })
            .map(cascade)
    });
    let fields = WindowFields::new(state, sidebar_width, false, placement, cx);
    open_with(app, Some(fields), placement, cx).ok()
}

/// Where a new window opens beside `placement`, as Explorer staggers its windows.
fn cascade(placement: WindowPlacement) -> WindowPlacement {
    let step = 32.0;
    WindowPlacement {
        x: placement.x + step,
        y: placement.y + step,
        ..placement
    }
}

fn open_with(
    app: Entity<OxydeApp>,
    fields: Option<WindowFields>,
    placement: Option<WindowPlacement>,
    cx: &mut App,
) -> Result<AnyWindowHandle, String> {
    app.update(cx, |this, cx| this.start_browsing(cx));
    let mut screens = Vec::new();
    if let Some(primary) = cx.primary_display() {
        screens.push(primary.visible_bounds());
    }
    screens.extend(
        cx.displays()
            .into_iter()
            .map(|display| display.visible_bounds()),
    );
    let screens = crate::window_geometry::restorable_screens(screens);
    let rem_size = app.read(cx).config.ui_rem_size;
    // Keep the title bar, navigation bar, sidebar and one usable file column visible.
    let rem = crate::scale::normalized_reference(rem_size) as f32;
    let min_size = size(px(rem * 45.0), px(rem * 30.0));
    #[cfg(not(target_os = "windows"))]
    let min_size = crate::window_geometry::fitting_min_size(min_size, &screens, px(rem * 3.0));
    let window_bounds = crate::window_geometry::restore(placement, &screens, min_size);
    let opened = cx.open_window(
        WindowOptions {
            app_id: Some(crate::APP_ID.into()),
            window_decorations: crate::window_decorations(),
            window_bounds: Some(window_bounds),
            window_min_size: Some(min_size),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                title: Some("Oxyde".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |window, cx| {
            app.update(cx, |this, cx| {
                this.observe_main_window(window, fields, false, cx)
            });
            let closing = app.clone();
            window.on_window_should_close(cx, move |window, cx| {
                // Alt+F4 or the compositor's close.
                close_requested(&closing, "native window close", window, cx)
            });
            let focus_handle = app.read(cx).focus_handle.clone();
            #[cfg(target_os = "windows")]
            let drag_owner = app.clone();
            window.on_next_frame(move |window, cx| {
                #[cfg(target_os = "windows")]
                crate::app::OxydeApp::install_file_drag(&drag_owner, window, cx);
                window.focus(&focus_handle, cx);
                match raw_window_handle::HasWindowHandle::window_handle(window) {
                    Ok(handle) => {
                        let platform = crate::platform::platform();
                        if let Err(error) = platform.identify_main_window(handle.as_raw()) {
                            log::warn!("Cannot give the window its taskbar identity: {error}");
                        }
                        if let Err(error) = platform.install_pointer_capture(handle.as_raw()) {
                            log::warn!("Cannot install pointer capture: {error}");
                        }
                        if let Err(error) =
                            platform.install_disk_image_autoplay_handler(handle.as_raw())
                        {
                            log::warn!("Cannot install disk-image AutoPlay handler: {error}");
                        }
                        let assets = crate::assets::EmbeddedAssetSource::new();
                        if let Ok(Some(icon_bytes)) =
                            gpui::AssetSource::load(&assets, "icons/logo.png")
                        {
                            platform.set_application_icon(handle.as_raw(), &icon_bytes);
                        }
                    }
                    Err(error) => log::warn!("Cannot access Oxyde window handle: {error}"),
                }
            });
            app
        },
    );
    opened.map(Into::into).map_err(|error| {
        log::error!("Cannot open the main window: {error:#}");
        format!("{error:#}")
    })
}

/// Whether `window`, asked to close (Alt+F4, the compositor), may go now. Another main
/// window left, it goes alone; the last one first asks about unfinished operations,
/// then ends Oxyde once the secondary windows have faded out behind it. A file chooser
/// left open keeps Oxyde, and the operations, running: the last browsing window then
/// goes alone too, with the tools only a browsing window opens. One Oxyde asked for
/// keeps the last browsing window instead, as those tools may have asked for it.
fn close_requested(
    app: &Entity<OxydeApp>,
    reason: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if app.read(cx).browsing_window_count() > 1 {
        return leave_others(app, window, false, cx);
    }
    if crate::app::file_chooser::keeps_open_for_own_chooser(app, cx) {
        return false;
    }
    if app.read(cx).chooser_open() {
        if !leave_others(app, window, false, cx) {
            return false;
        }
        let _ = crate::app::duplicates::close_duplicate_windows(cx)
            | crate::app::batch_rename::close_windows(cx)
            | crate::app::advanced_search::close_advanced_search_windows(cx)
            | crate::app::theme_window::close_theme_windows(cx);
        return true;
    }
    if !app.update(cx, |app, cx| app.may_quit(window, cx)) {
        return false;
    }
    end_last(app, reason, window, cx)
}

/// Closes `window` the way its close button does; see `close_requested`.
pub(crate) fn close(
    app: &Entity<OxydeApp>,
    reason: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    if close_requested(app, reason, window, cx) {
        window.remove_window();
    }
}

/// Closes `window`, the last main window, without asking: no operation is left, or they
/// were cancelled. True when it may go at once; otherwise it goes once the secondary
/// windows have faded out.
fn end_last(
    app: &Entity<OxydeApp>,
    reason: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    app.update(cx, |app, cx| {
        app.stop_viewers(cx);
        let together = app.keep_windows_closed_together();
        app.forget_main_window(window.window_handle().window_id());
        if together {
            app.save_workspace(cx);
        }
    });
    // Oxyde ends with its last window, and a file chooser waiting for the user is one:
    // the shutdown starts when it closes.
    if !app.read(cx).chooser_open() && !crate::platform::platform().answering_file_chooser() {
        app.read(cx).shutdown_trace.requested(reason);
    }
    // Closed here, after the secondary windows have faded out behind it.
    let delayed = close_secondary_windows(cx);
    if delayed {
        remove_main_window(window, cx);
    }
    !delayed
}

/// Closes `window`, whose last tab moved to another main window, which comes forward.
pub(crate) fn close_emptied(app: &Entity<OxydeApp>, window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, window, cx| {
        if leave_others(app, window, true, cx) {
            window.remove_window();
        }
    });
}

/// `window` closes while other main windows stay; operations go on. Unless `emptied`,
/// its tabs join the recently closed ones of the window that takes over, which comes
/// forward on Windows (the desktop brings it on Linux), and it may stay in the session
/// (`note_closing_window`). Its Properties windows close. A prompt it shows, a file
/// chooser it asked for, or permissions being applied, keep it open.
fn leave_others(app: &Entity<OxydeApp>, window: &mut Window, emptied: bool, cx: &mut App) -> bool {
    let id = window.window_handle().window_id();
    if super::super::dialog_windows::activate_owned_dialog(id, cx)
        || crate::app::file_chooser::keeps_open_for_chooser(&app.downgrade(), id, cx)
        || !super::super::properties::close_properties_windows_of(id, cx)
    {
        return false;
    }
    crate::components::tooltip::hover::close_native_windows(cx);
    crate::components::popup::close_all(cx);
    let heir = app.update(cx, |app, cx| {
        let closed = app.forget_main_window(id);
        if let Some(closed) = closed.filter(|_| !emptied) {
            app.note_closing_window(&closed);
            app.state.remember_tabs_of(closed.state());
        }
        app.sync_viewers(cx);
        app.reconcile_watchers(cx);
        app.save_workspace(cx);
        cx.notify();
        app.current_main_window()
    });
    // Linux desktops focus the next window themselves. Asked here, an activation token
    // whose window closes next, as the desktop's Quit closes them all, leaves Mutter's
    // launch feedback, a busy pointer, for 15 seconds.
    if cfg!(target_os = "windows") {
        if let Some(heir) = heir.filter(|_| !emptied) {
            let _ = heir.update(cx, |_, window, _| window.activate_window());
        }
    }
    true
}

/// `window`, a main window, went without Oxyde closing it: Windows destroys a file
/// chooser with the window that owns it, an application's window that went away. Its
/// application gets no answer, and Oxyde goes on without it, its operations shown
/// when it was the last window.
pub(crate) fn lost(app: &Entity<OxydeApp>, window: WindowId, cx: &mut App) {
    log::warn!("main window {window:?} went without being closed");
    if let Some(form) = app.read(cx).window_chooser_form(window) {
        form.update(cx, |form, cx| form.abandon(cx));
    }
    app.update(cx, |app, cx| {
        if let Some(closed) = app.forget_main_window(window) {
            app.state.remember_tabs_of(closed.state());
        }
        app.sync_viewers(cx);
        app.reconcile_watchers(cx);
        app.save_workspace(cx);
        cx.notify();
    });
    crate::components::operations::keep_operations_shown(app, cx);
}

/// Closes every main window, the last one as its close button does without asking:
/// to quit after the operations were cancelled, or for an update.
pub(crate) fn close_all(app: &Entity<OxydeApp>, reason: &'static str, cx: &mut App) {
    // The session keeps every window, as quitting leaves them.
    let windows: Vec<_> = app.update(cx, |app, cx| {
        app.flush_window_geometry(cx);
        app.save_workspace(cx);
        app.end_session();
        app.browsing_windows()
            .map(super::MainWindow::handle)
            .collect()
    });
    let Some((last, others)) = windows.split_last() else {
        return;
    };
    for other in others {
        app.update(cx, |app, _| app.forget_main_window(other.window_id()));
        let _ = other.update(cx, |_, window, _| window.remove_window());
    }
    let _ = last.update(cx, |_, window, cx| {
        if end_last(app, reason, window, cx) {
            window.remove_window();
        }
    });
}
