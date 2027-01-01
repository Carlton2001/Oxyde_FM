use super::{OxydeApp, ToastKind};
use crate::components::{conflict_dialog, tool_window};
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

fn menu_position(
    position: Point<Pixels>,
    menu: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    point(
        position
            .x
            .clamp(px(0.0), (viewport.width - menu.width).max(px(0.0))),
        position
            .y
            .clamp(px(0.0), (viewport.height - menu.height).max(px(0.0))),
    )
}

#[cfg(test)]
#[path = "dialog_windows/tests/menu_position.rs"]
mod menu_position_tests;

mod fixed;
mod keyboard;
mod shown;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum DialogKind {
    Trash,
    Conflict,
    FailedItem,
    Administrator,
    Rename,
    Network,
    NetworkForce,
    RemoteLogin,
    ArchivePassword,
    VolumePassword,
    OpenWith,
    TrashDelete,
    SettingsConfirmation,
    Notice,
    QuitConfirmation,
    OpenMany,
    Format,
    RunProgram,
}

/// What has one window at most: a kind of dialog, or in each main window for a name typed there.
pub(super) type DialogSlot = (DialogKind, Option<WindowId>);

impl DialogKind {
    pub(super) const FIXED: [Self; 15] = [
        Self::Rename,
        Self::Administrator,
        Self::Network,
        Self::NetworkForce,
        Self::RemoteLogin,
        Self::ArchivePassword,
        Self::VolumePassword,
        Self::OpenWith,
        Self::TrashDelete,
        Self::SettingsConfirmation,
        Self::Notice,
        Self::QuitConfirmation,
        Self::OpenMany,
        Self::Format,
        Self::RunProgram,
    ];

    fn slot(self, over: WindowId) -> DialogSlot {
        (self, (self == Self::Rename).then_some(over))
    }
    fn active(self, app: &OxydeApp) -> bool {
        match self {
            Self::Trash => app.trash_settings.is_some(),
            Self::Conflict => !app.pending_file_operations.is_empty(),
            Self::FailedItem => !app.failed_items.is_empty(),
            _ => self.fixed_active(app),
        }
    }
    /// What tells the question a window opened for from the one that follows it.
    pub(super) fn request(self, app: &OxydeApp) -> Option<u64> {
        match self {
            Self::Trash => app
                .trash_settings
                .as_ref()
                .map(|dialog| dialog.request_id().as_u64()),
            Self::Administrator => app.administrator_prompts.front().map(|prompt| prompt.id),
            Self::RunProgram => app.run_program.as_ref().map(|prompt| prompt.id),
            // The next question or notice shows in the same window, unless it comes from
            // another main window.
            Self::Notice => app.notice_window.map(|window| window.as_u64()),
            Self::Conflict => app
                .pending_file_operations
                .front()
                .and_then(|pending| pending.window)
                .map(|window| window.as_u64()),
            Self::FailedItem => app
                .failed_items
                .front()
                .and_then(|prompt| prompt.window)
                .map(|window| window.as_u64()),
            _ => None,
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Trash | Self::TrashDelete => "icons/trash.svg",
            Self::Conflict => "icons/copy-x.svg",
            Self::Administrator => crate::components::administrator_dialog::ICON,
            Self::Rename => "icons/pencil.svg",
            Self::Network | Self::NetworkForce | Self::RemoteLogin => "icons/server.svg",
            Self::ArchivePassword | Self::VolumePassword => "icons/key.svg",
            Self::OpenWith => "icons/app-window-plus.svg",
            Self::SettingsConfirmation => "icons/settings.svg",
            Self::Notice => "icons/circle-x.svg",
            Self::QuitConfirmation | Self::FailedItem => "icons/triangle-exclamation-point.svg",
            Self::OpenMany => "icons/folder-open.svg",
            Self::Format => "icons/hard-drive.svg",
            Self::RunProgram => crate::components::run_program_dialog::ICON,
        }
    }
}

pub(super) struct DialogWindow {
    owner: WeakEntity<OxydeApp>,
    /// The main window it opened over.
    owner_window: AnyWindowHandle,
    kind: DialogKind,
    advanced: bool,
    request: Option<u64>,
    shown: shown::Shown,
    simple_size: Option<Size<Pixels>>,
    restoring_simple_width: Option<Pixels>,
    /// It has the keyboard, or had it as it closed.
    active: bool,
    context_menus: Vec<super::ContextMenuInstance>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// Makes `owner` own the dialog `window`; `locking`, it takes no input until the dialog goes.
pub(super) fn attach(
    window: raw_window_handle::RawWindowHandle,
    owner: raw_window_handle::RawWindowHandle,
    locking: bool,
) {
    let platform = crate::platform::platform();
    let attached = if locking {
        platform
            .configure_fixed_dialog(window, owner)
            .or_else(|error| {
                log::debug!("{error}");
                platform.set_window_owner(window, owner)
            })
    } else {
        platform.set_window_owner(window, owner)
    };
    if let Err(error) = attached {
        log::warn!("Cannot attach dialog window to Oxyde: {error}");
    }
}

pub(crate) fn close_dialog_windows(cx: &mut App) {
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<DialogWindow>() {
            let _ = handle.update(cx, |_, window, cx| {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            });
        }
    }
}

/// Brings forward a dialog open over the main window `owner`; false when it has none.
pub(crate) fn activate_owned_dialog(owner: WindowId, cx: &mut App) -> bool {
    let dialog = cx.windows().into_iter().find(|handle| {
        handle
            .downcast::<DialogWindow>()
            .and_then(|handle| handle.read(cx).ok())
            .is_some_and(|view| view.owner_window.window_id() == owner)
    });
    dialog.is_some_and(|dialog| {
        dialog
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    })
}

/// The window showing the question about a failed item that is first now, with the main
/// window it is over.
pub(super) fn failed_item_window(
    app: &OxydeApp,
    cx: &App,
) -> Option<(AnyWindowHandle, AnyWindowHandle)> {
    cx.windows().into_iter().find_map(|handle| {
        let view = handle.downcast::<DialogWindow>()?.read(cx).ok()?;
        let shows = view.kind == DialogKind::FailedItem && view.request == view.kind.request(app);
        shows.then_some((handle, view.owner_window))
    })
}

pub(super) fn activate_trash_window(cx: &mut App) {
    activate_window_of(DialogKind::Trash, cx);
}

/// Brings forward the prompt of `kind`, when one is open.
pub(super) fn activate_window_of(kind: DialogKind, cx: &mut App) {
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<DialogWindow>() {
            if handle.read(cx).is_ok_and(|view| view.kind == kind) {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
                return;
            }
        }
    }
}

pub(super) fn show_text_menu(
    items: Vec<crate::components::dropdown::DropdownItem>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(view) = window.root::<DialogWindow>().flatten() else {
        return false;
    };
    view.update(cx, |view, cx| {
        view.context_menus = vec![super::ContextMenuInstance {
            shortcuts: true,
            native_bounds: None,
            position,
            content: super::ContextMenuContent::Items(items),
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        }];
        cx.notify();
    });
    true
}

impl OxydeApp {
    pub(super) fn ensure_dialog_window(
        &mut self,
        kind: DialogKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = kind.slot(window.window_handle().window_id());
        if !kind.active(self) || self.dialog_windows_open.contains(&slot) {
            return;
        }
        // A prompt opens over the main window the user works in, or the one it names; an
        // operation's notice, conflicts or failed item over the main window it was asked in while
        // that one is open, else over the active browsing window, waiting for one if
        // need be. Without any, the operations window asks over itself.
        let origin = match kind {
            DialogKind::Notice => Some(self.notice_window),
            DialogKind::Conflict => self
                .pending_file_operations
                .front()
                .map(|pending| pending.window),
            DialogKind::FailedItem => self.failed_items.front().map(|prompt| prompt.window),
            DialogKind::Administrator => self
                .administrator_prompts
                .front()
                .map(|prompt| prompt.window),
            DialogKind::RunProgram => self.run_program.as_ref().map(|prompt| prompt.window),
            _ => None,
        };
        let over = match origin {
            Some(origin) => match self.report_window(origin) {
                Some(over) => Some(over),
                None if self.is_main_window(window.window_handle().window_id()) => return,
                None => None,
            },
            None => kind.fixed_owner(self).or_else(|| self.active_main_window()),
        };
        if over.is_some_and(|over| over != window.window_handle()) {
            return;
        }
        self.dialog_windows_open.insert(slot);
        let owner = cx.entity().downgrade();
        // Minimized, a window is off every screen: the prompt goes where it comes back.
        let owner_bounds = if window.visibility().is_visible() {
            window.bounds()
        } else {
            window.window_bounds().get_bounds()
        };
        let owner_window = window.window_handle();
        let origin = owner_bounds.origin + point(px(60.0), px(60.0));
        let native_owner = {
            raw_window_handle::HasWindowHandle::window_handle(window)
                .ok()
                .map(|handle| handle.as_raw())
        };
        let rem = self.ui_rem_size() as f32;
        // A prompt a key opened shows where its keyboard is from the start.
        let keyboard = window.last_input_was_keyboard();
        cx.defer(move |cx| {
            let Some(main) = owner.upgrade() else {
                return;
            };
            // Away from any window, the last active one has its fields on `OxydeApp`.
            let active = main.update(cx, |app, _| {
                app.enter_window(owner_window.window_id());
                let active = kind.active(app);
                if !active {
                    app.dialog_windows_open.remove(&slot);
                }
                active
            });
            if !active {
                return;
            }
            let close = owner.clone();
            let request = kind.request(main.read(cx));
            let initial_focus = kind.initial_focus(main.read(cx), cx);
            let restore_focus = main.read(cx).focus_handle.clone();
            let before = cx.active_window();
            let fixed_size = size(px(rem * kind.fixed_width()), px(rem * 10.0));
            let options = if kind.is_fixed() {
                // The native lock owns placement; start centered to avoid a jump.
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        owner_bounds.center()
                            - point(fixed_size.width / 2.0, fixed_size.height / 2.0),
                        fixed_size,
                    ))),
                    is_resizable: false,
                    is_minimizable: false,
                    parent_window: Some(owner_window),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    // As on Windows, the owner takes no input while the prompt is open.
                    #[cfg(target_os = "linux")]
                    kind: if kind.locks_owner() {
                        WindowKind::Dialog
                    } else {
                        WindowKind::Floating
                    },
                    ..Default::default()
                }
            } else {
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(crate::app::tool_geometry::restore(
                        kind.icon(),
                        Bounds::new(
                            origin,
                            size(
                                px(rem
                                    * if kind == DialogKind::Trash {
                                        28.0
                                    } else {
                                        44.0
                                    }),
                                px(rem * 38.0),
                            ),
                        ),
                        cx,
                    )),
                    is_resizable: matches!(kind, DialogKind::Conflict),
                    window_min_size: matches!(kind, DialogKind::Conflict)
                        .then_some(size(px(rem * 40.0), px(rem * 12.0))),
                    is_minimizable: true,
                    parent_window: Some(owner_window),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    #[cfg(target_os = "linux")]
                    kind: WindowKind::Floating,
                    ..Default::default()
                }
            };
            let result = cx.open_window(options, move |window, cx| {
                window.set_rem_size(px(rem));
                if keyboard {
                    window.set_last_input_keyboard();
                }
                if let (Some(owner), Ok(handle)) = (
                    native_owner,
                    raw_window_handle::HasWindowHandle::window_handle(window),
                ) {
                    attach(handle.as_raw(), owner, kind.locks_owner());
                }
                tool_window::install_icon(kind.icon(), window);
                let closing = close.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    let Some(main) = closing.upgrade() else {
                        crate::components::tool_window::close_transients(window, cx);
                        return true;
                    };
                    // The question on screen: another one may be first since. Alt+F4 may
                    // still be typed for something else.
                    let question = window.root::<DialogWindow>().flatten().map(|view| {
                        let shown = &view.read(cx).shown;
                        let ignored = shown.ignores_keys(std::time::Instant::now());
                        (shown.question().cloned(), ignored)
                    });
                    let (question, ignored) = question.unwrap_or_default();
                    if ignored {
                        return false;
                    }
                    let allowed = main.update(cx, |app, cx| {
                        if kind.request(app) != request {
                            return true;
                        }
                        match kind {
                            DialogKind::Trash => {
                                if app.trash_settings.as_ref().is_some_and(|d| d.busy) {
                                    return false;
                                }
                                app.trash_settings = None;
                                cx.notify();
                            }
                            DialogKind::Conflict | DialogKind::FailedItem => {
                                if let Some(question) = &question {
                                    app.cancel_question(question, cx);
                                }
                            }
                            _ => return kind.request_fixed_close(app, window, cx),
                        }
                        true
                    });
                    if allowed {
                        crate::components::tool_window::close_transients(window, cx);
                    }
                    allowed
                });
                cx.new(|cx| {
                    let Some(main) = owner.upgrade() else {
                        unreachable!()
                    };
                    // Close from the notification, before a frame without content
                    // is presented: DWM would fade out that blank surface.
                    let observed = cx.observe_in(
                        &main,
                        window,
                        |view: &mut DialogWindow, main, window, cx| {
                            let open = view.kind.active(main.read(cx))
                                && view.kind.request(main.read(cx)) == view.request;
                            if open {
                                cx.notify();
                            } else {
                                crate::components::tool_window::close_transients(window, cx);
                                window.remove_window();
                            }
                        },
                    );
                    let released = cx.observe_release_in(&main, window, |_, _, window, cx| {
                        crate::components::tool_window::close_transients(window, cx);
                        window.remove_window()
                    });
                    let mut subscriptions = vec![observed, released];
                    // A control that goes away focused (« Advanced » once pressed) left
                    // nothing focused, and the keyboard reached nothing until a click.
                    subscriptions.push(cx.on_focus_lost(
                        window,
                        |view: &mut DialogWindow, window, cx| {
                            let Some(main) = view.owner.upgrade() else {
                                return;
                            };
                            let app = main.read(cx);
                            let target = match view.kind {
                                DialogKind::Conflict => app
                                    .pending_file_operations
                                    .front()
                                    .and_then(|pending| pending.dialog.focus_handle()),
                                DialogKind::Trash => app
                                    .trash_settings
                                    .as_ref()
                                    .map(|dialog| dialog.focus.clone()),
                                kind => Some(
                                    kind.initial_focus(app, cx)
                                        .unwrap_or_else(|| view.focus.clone()),
                                ),
                            };
                            if let Some(target) = target {
                                window.focus(&target, cx);
                            }
                        },
                    ));
                    if kind.locks_owner() {
                        // A modal prompt is part of its owner: the owner header stays active
                        // with it, and follows it when the user leaves for another application.
                        let dialog_id = window.window_handle().window_id();
                        crate::components::backdrop::attach(dialog_id, owner_window.window_id());
                        subscriptions.push(cx.observe_window_activation(
                            window,
                            move |view: &mut DialogWindow, window, cx| {
                                view.active = window.is_window_active();
                                crate::components::backdrop::dialog_activation(window);
                                let _ = owner_window.update(cx, |_, window, _| window.refresh());
                            },
                        ));
                        cx.on_release(move |_, _| crate::components::backdrop::detach(dialog_id))
                            .detach();
                    }
                    let cleanup = owner.clone();
                    let dialog_focus = initial_focus.clone();
                    cx.on_release(move |view, cx| {
                        let gives_back = kind.locks_owner() && view.active;
                        if let Some(main) = cleanup.upgrade() {
                            main.update(cx, |app, cx| {
                                app.dialog_windows_open.remove(&slot);
                                cx.notify();
                            });
                        }
                        if kind.is_fixed() {
                            // Dialog callbacks focus inside this window; give
                            // the owner its keyboard back when it kept a stale target.
                            cx.defer(move |cx| {
                                let _ = owner_window.update(cx, |_, window, cx| {
                                    let stale = window.focused(cx).is_none_or(|focused| {
                                        dialog_focus.as_ref() == Some(&focused)
                                    });
                                    if stale {
                                        window.focus(&restore_focus, cx);
                                    }
                                });
                                if gives_back {
                                    keyboard::give_back(kind, owner_window.window_id(), before, cx);
                                }
                            });
                        }
                    })
                    .detach();
                    main.update(cx, |app, cx| match kind {
                        DialogKind::Trash => {
                            if let Some(dialog) = &app.trash_settings {
                                window.focus(&dialog.focus, cx);
                            }
                        }
                        DialogKind::Conflict => {
                            if let Some(pending) = app.pending_file_operations.front_mut() {
                                pending.dialog.reset_focus();
                            }
                        }
                        _ => {}
                    });
                    let focus = cx.focus_handle();
                    if kind.is_fixed() {
                        window.focus(initial_focus.as_ref().unwrap_or(&focus), cx);
                    }
                    DialogWindow {
                        owner,
                        owner_window,
                        kind,
                        advanced: false,
                        request,
                        shown: Default::default(),
                        simple_size: None,
                        restoring_simple_width: None,
                        active: false,
                        context_menus: Vec::new(),
                        focus,
                        _subscriptions: subscriptions,
                    }
                })
            });
            if let Err(error) = result {
                log::error!("Cannot open independent dialog: {error}");
                main.update(cx, |app, cx| {
                    app.dialog_windows_open.remove(&slot);
                    let unshown = (kind == DialogKind::Notice)
                        .then(|| fixed::notice_text(app, cx.i18n()))
                        .flatten();
                    match kind {
                        DialogKind::Trash => app.trash_settings = None,
                        DialogKind::Conflict => {
                            app.pending_file_operations.pop_front();
                        }
                        _ => kind.discard_fixed(app, cx),
                    }
                    // Another window would fail as this one did.
                    let error = unshown.unwrap_or_else(|| error.to_string());
                    app.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx);
                    cx.notify();
                });
            }
        });
    }
}

impl Render for DialogWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            };
            return div().into_any_element();
        };
        // Its first draw comes before any window is updated: the fields of the last active
        // window would be on `OxydeApp`, and a rename prompt would close over another one.
        if self.kind.locks_owner() {
            let locked = self.owner_window.window_id();
            owner.update(cx, |app, _| app.enter_window(locked));
        }
        if !self.kind.active(owner.read(cx)) {
            {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            };
            return div().into_any_element();
        }
        if self.kind.request(owner.read(cx)) != self.request {
            {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            };
            return div().into_any_element();
        }
        let advanced = matches!(self.kind, DialogKind::Conflict)
            && owner
                .read(cx)
                .pending_file_operations
                .front()
                .is_some_and(|p| p.dialog.is_advanced());
        let question = self.kind.question(owner.read(cx));
        self.shown.show(question, std::time::Instant::now());
        window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        if advanced != self.advanced {
            let requested_size = if advanced {
                self.simple_size = Some(window.viewport_size());
                size(window.rem_size() * 62.0, window.rem_size() * 42.0)
            } else {
                let restored = self.simple_size.unwrap_or(window.viewport_size());
                self.restoring_simple_width = Some(restored.width);
                restored
            };
            window.on_next_frame(move |window, cx| {
                if window
                    .root::<DialogWindow>()
                    .flatten()
                    .is_none_or(|view| view.read(cx).advanced != advanced)
                {
                    return;
                }
                if window.is_maximized() {
                    window.zoom_window();
                }
                window.resize(requested_size);
            });
            self.advanced = advanced;
        }
        if matches!(self.kind, DialogKind::Trash) {
            window.set_window_title(cx.i18n().text(Message::TrashProperties).as_ref());
        }
        let kind = self.kind;
        if self
            .restoring_simple_width
            .is_some_and(|width| (window.viewport_size().width - width).abs() <= px(1.0))
        {
            self.restoring_simple_width = None;
        }
        // The restored size is the window's; the dialog measures its content, inside the margin.
        let margin = window.viewport_size().width
            - crate::components::client_decorations::content_bounds(window)
                .size
                .width;
        let simple_width = self.restoring_simple_width.map(|width| width - margin);
        if kind.is_fixed() && window.focused(cx).is_none() {
            let focus = kind
                .initial_focus(owner.read(cx), cx)
                .unwrap_or_else(|| self.focus.clone());
            window.focus(&focus, cx);
        }
        let focus = self.focus.clone();
        let content = owner.update(cx, |app, cx| match kind {
            DialogKind::Trash => {
                super::trash_settings::render(app, owner.clone(), window, cx).into_any_element()
            }
            DialogKind::Conflict => {
                let system = app.use_system_icons();
                let pending = app.pending_file_operations.front_mut().unwrap();
                conflict_dialog::render_conflict_dialog(
                    pending,
                    system,
                    simple_width,
                    window,
                    owner.clone(),
                    cx,
                )
                .into_any_element()
            }
            _ => kind.render_fixed(app, owner.clone(), &focus, window, cx),
        });
        let root = div()
            .size_full()
            .relative()
            .bg(cx.theme().active_background)
            .text_color(cx.theme().text)
            .font_family("Inter")
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let now = std::time::Instant::now();
                if view.shown.ignores(key, event.is_held, now) {
                    cx.stop_propagation();
                }
            }))
            // In a field, Enter is an action, which comes before the keys.
            .capture_action(|_: &crate::components::input::Enter, window, cx| {
                if window.last_key_was_held() {
                    cx.stop_propagation();
                }
            })
            .child(content);
        let mut root = root;
        for (index, menu) in self.context_menus.iter().enumerate() {
            let super::ContextMenuContent::Items(items) = &menu.content else {
                continue;
            };
            let handle = cx.entity();
            if crate::components::popup::supported(window, cx) {
                let scroll = menu.scroll_handle.clone();
                crate::components::popup::text_menu(
                    format!("dialog-text-menu-{index}"),
                    crate::components::popup::PopupAnchor::point(menu.position, false),
                    handle,
                    owner.clone(),
                    items.clone(),
                    scroll.clone(),
                    None,
                    window,
                    cx,
                    move |view| {
                        view.context_menus.get(index).is_some_and(|menu| {
                            std::rc::Rc::ptr_eq(&menu.scroll_handle.0, &scroll.0)
                        })
                    },
                    |view, _, cx| {
                        view.context_menus.clear();
                        cx.notify();
                    },
                );
                continue;
            }
            {
                let close = handle.clone();
                let measured = handle.clone();
                let menu_size = size(
                    if menu.width > px(0.0) {
                        menu.width
                    } else {
                        crate::scale::rem_pixels(rems(13.0))
                    },
                    crate::scale::rem_pixels(rems(items.len() as f32 * 1.625 + 1.0)),
                );
                // The root starts after the Linux shadow margin; menu positions are window points.
                let shown = crate::components::client_decorations::content_bounds(window);
                let position = menu_position(menu.position - shown.origin, menu_size, shown.size);
                root = root.child(deferred(
                    div().absolute().left(position.x).top(position.y).child(
                        crate::components::dropdown::GenericDropdown {
                            id: ("dialog-text-menu", index).into(),
                            items: items.clone(),
                            pins: Default::default(),
                            reserve_icon_space: true,
                            is_context_menu: true,
                            shortcuts: menu.shortcuts,
                            scroll_handle: menu.scroll_handle.clone(),
                            h_app: owner.clone(),
                            on_drag: std::rc::Rc::new(|_, _, _, _, _| {}),
                            on_close: std::rc::Rc::new(move |_, cx| {
                                close.update(cx, |view, cx| {
                                    view.context_menus.clear();
                                    cx.notify();
                                })
                            }),
                            on_outside: None,
                            width: None,
                            min_width: None,
                            max_height: crate::scale::logical(480.0)
                                .min(shown.size.height.as_f32()),
                            is_dragging: false,
                            header: None,
                            footer: None,
                            on_item_hover: None,
                            on_width_calculated: Some(std::rc::Rc::new(move |width, cx| {
                                measured.update(cx, |view, cx| {
                                    if let Some(menu) = view.context_menus.get_mut(index) {
                                        if menu.width != width {
                                            menu.width = width;
                                            cx.notify();
                                        }
                                    }
                                });
                            })),
                            on_hover_change: None,
                        },
                    ),
                ));
            }
        }
        crate::components::client_decorations::frame(root, cx.theme().border, window, cx)
    }
}
