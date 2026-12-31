//! The operations window's opening and closing. A file chooser shows the operations
//! started there in it, and leaves them in it when it closes: Oxyde, which may have no
//! other window, then lives on with it until they end or the user confirms quitting.
use super::OperationsPanelView;
use crate::app::OxydeApp;
use crate::i18n::{I18nContext, Message};
use gpui::*;

pub(crate) fn close_operations_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<OperationsPanelView>() {
            closed |= handle
                .update(cx, |_, window, cx| {
                    super::super::tool_window::close_transients(window, cx);
                    window.remove_window();
                })
                .is_ok();
        }
    }
    closed
}

/// Opens the operations window, or brings it forward, on `operation` when given,
/// else on the newest running one; with none running, the selection stays.
pub(crate) fn open_operations_window(
    app: Entity<OxydeApp>,
    operation: Option<String>,
    cx: &mut App,
) {
    if app.read(cx).file_ops.operation_counts().0 == 0 {
        return;
    }
    let operation = operation.or_else(|| newest_running(&app, cx));
    if bring_forward(operation.clone(), cx) {
        return;
    }
    cx.defer(move |cx| {
        if app.read(cx).file_ops.operation_counts().0 == 0 {
            return;
        }
        if !bring_forward(operation.clone(), cx) {
            open(&app, operation, cx);
        }
    });
}

/// Before a file chooser goes: when no main window stays and operations still run, the
/// operations window opens at once, as the last window gone would end Oxyde.
pub(crate) fn keep_operations_shown(app: &Entity<OxydeApp>, cx: &mut App) {
    let app_state = app.read(cx);
    if app_state.active_main_window().is_some() || app_state.file_ops.operation_counts().1 == 0 {
        return;
    }
    let has_window = cx
        .windows()
        .iter()
        .any(|handle| handle.downcast::<OperationsPanelView>().is_some());
    if !has_window {
        let operation = newest_running(app, cx);
        open(app, operation, cx);
    }
}

/// Closes the operations window, unless it is Oxyde's last and operations run: the
/// prompt a main window shows on quitting then asks over it.
pub(super) fn close(app: &WeakEntity<OxydeApp>, window: &mut Window, cx: &mut App) {
    if may_close(app, window, cx) {
        super::super::tool_window::close_transients(window, cx);
        window.remove_window();
    }
}

fn may_close(app: &WeakEntity<OxydeApp>, window: &mut Window, cx: &mut App) -> bool {
    let Some(app) = app.upgrade() else {
        return true;
    };
    if app.read(cx).active_main_window().is_some() {
        return true;
    }
    app.update(cx, |app, cx| app.may_close_last_window(window, cx))
}

fn newest_running(app: &Entity<OxydeApp>, cx: &App) -> Option<String> {
    app.read(cx)
        .file_ops
        .list_summaries()
        .into_iter()
        .rev()
        .find(|summary| !super::is_final(&summary.progress.status))
        .map(|summary| summary.progress.id)
}

/// Shows `operation` in the operations window already open; false without one.
fn bring_forward(operation: Option<String>, cx: &mut App) -> bool {
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<OperationsPanelView>() {
            let operation = operation.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |view, window, cx| {
                    if let Some(operation) = operation {
                        view.select(operation, cx);
                    }
                    window.activate_window();
                });
            });
            return true;
        }
    }
    false
}

/// Opens the window now; its render reads `app`, which must not be in an update.
fn open(app: &Entity<OxydeApp>, operation: Option<String>, cx: &mut App) {
    let Some(view) = app.read(cx).operations_panel_view.clone() else {
        return;
    };
    let closing = app.downgrade();
    let appearance = app.downgrade();
    let title = cx.i18n().text(Message::OpsShowPanel);
    if let Err(error) = cx.open_window(
        WindowOptions {
            app_id: Some(crate::APP_ID.into()),
            window_decorations: crate::window_decorations(),
            window_bounds: Some(crate::app::tool_geometry::restore_sized(
                "icons/download.svg",
                Bounds::new(point(px(160.0), px(140.0)), size(px(1000.0), px(640.0))),
                cx,
            )),
            // The list beside a details list keeping its name column readable.
            window_min_size: Some(size(
                px(crate::scale::logical(760.0)),
                px(crate::scale::logical(460.0)),
            )),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                title: Some(title),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |window, cx| {
            super::super::tool_window::install_icon("icons/download.svg", window);
            window.on_window_should_close(cx, move |window, cx| {
                let allowed = may_close(&closing, window, cx);
                if allowed {
                    super::super::tool_window::close_transients(window, cx);
                }
                allowed
            });
            view.update(cx, |view, cx| view.attach(operation, window, cx));
            // It may outlive the main windows, which follow the system's mode themselves.
            let _ = appearance.update(cx, |app, cx| {
                app.observe_system_mode(window, cx).detach();
            });
            view
        },
    ) {
        log::error!("Cannot open operations window: {error}");
    }
}
