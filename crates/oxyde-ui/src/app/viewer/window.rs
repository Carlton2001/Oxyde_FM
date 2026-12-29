use super::Viewer;
use crate::{
    components::{
        tool_window,
        tooltip::{NativeTooltipExt, Tooltip},
    },
    elements::bar_button,
    i18n::{I18nContext, Message},
    theme::ThemeContext,
};
use gpui::{prelude::*, *};

pub(super) struct ViewerWindow {
    viewer: Entity<Viewer>,
    /// Title last given to the window, so a render only writes a changed one.
    title: SharedString,
    _subscriptions: Vec<Subscription>,
}

pub(crate) fn close_viewer_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<ViewerWindow>() {
            closed |= handle
                .update(cx, |view, window, cx| {
                    view.viewer.update(cx, |viewer, _| viewer.media = None);
                    super::media_overlay::release_surface_overlays(window);
                    tool_window::close_transients(window, cx);
                    window.remove_window();
                })
                .is_ok();
        }
    }
    closed
}

/// Closes the Viewer's window; one opened from a tab gives the Viewer back to its pane.
pub(super) fn close(window: &mut Window, cx: &mut App) {
    super::media_overlay::release_surface_overlays(window);
    tool_window::close_transients(window, cx);
    window.remove_window();
}

/// A title bar button, named beside its icon when `label` is given; its tooltip
/// names its keys.
fn title_button(
    id: &'static str,
    icon: &'static str,
    label: Option<Message>,
    tooltip: Message,
    shortcut: Option<SharedString>,
    active: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = *cx.theme();
    bar_button::fill(
        bar_button::cell(id, crate::style::NAV_BAR_HEIGHT),
        true,
        active,
        theme,
    )
    // A label saying it all needs no tooltip.
    .when(
        !active && (label.is_none() || shortcut.is_some()),
        |button| button.fixed_tooltip(Tooltip::with_shortcut(cx.i18n().text(tooltip), shortcut)),
    )
    .child(bar_button::icon(
        icon,
        bar_button::icon_color(true, active, theme),
    ))
    .when_some(label, |button, label| {
        bar_button::labelled(button, rems(0.375))
            .text_color(theme.text)
            .text_size(rems(0.8125))
            .child(cx.i18n().text(label))
    })
}

impl Viewer {
    /// Keys of the Viewer's own window: Esc closes it, Space too unless it plays a
    /// sound or a video, Enter hands the file to its application and F11 switches
    /// fullscreen.
    pub(super) fn window_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        match keystroke.key.as_str() {
            "escape" => close(window, cx),
            // Space opened the window and closes it, as it pauses a sound or a video.
            "space" if !self.plays_media() => close(window, cx),
            "enter" if self.openable() => self.open_in_default_application(window, cx),
            // Fullscreen reached on a picture still leaves from any other file.
            "f11" if self.fullscreen_capable() || window.is_fullscreen() => {
                self.toggle_preview_fullscreen(window, cx)
            }
            _ => return false,
        }
        true
    }

    /// A folder has no application to open it besides Oxyde.
    fn openable(&self) -> bool {
        self.file.as_ref().is_some_and(|file| !file.is_dir)
    }

    /// Opens the shown file in its system application, an archive included, and
    /// closes the window: the application takes over.
    fn open_in_default_application(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self
            .file
            .as_ref()
            .filter(|file| !file.is_dir)
            .map(|file| file.path.clone())
        else {
            return;
        };
        let source_tab = self.source.tab.clone();
        let owner = self.owner.clone();
        // Opening pauses every Viewer's player, this one included: it must not be
        // borrowed by the event that asks for it.
        cx.defer(move |cx| {
            let _ = owner.update(cx, |owner, cx| {
                owner.enter_window_of_tab(&source_tab);
                // As from the list: a program is asked about.
                owner.open_file_or_program(path, cx);
            });
        });
        close(window, cx);
    }

    /// The display options, then opening in the application, with another one, copying
    /// the image and fullscreen.
    fn render_window_actions(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let open_with = self.open_with_path().is_some().then(|| {
            let button = title_button(
                "viewer-open-with",
                "icons/app-window-plus.svg",
                Some(Message::OpenWith),
                Message::OpenWith,
                None,
                self.open_with_menu_open(),
                cx,
            )
            // Its menu opens below, as a list's does.
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(cx.theme().text),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.toggle_open_with_menu(cx)),
            );
            self.with_open_with_menu(button, window, cx)
        });
        self.render_display_options(cx)
            .when(self.openable(), |bar| {
                bar.child(
                    title_button(
                        "viewer-open-application",
                        "icons/folder-open.svg",
                        Some(Message::Open),
                        Message::ViewerOpenInApplication,
                        Some(crate::shortcuts::key_label("enter", cx.i18n()).into()),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_in_default_application(window, cx)
                    })),
                )
            })
            .children(open_with)
            .when(self.shows_image(), |bar| {
                bar.child(
                    title_button(
                        "viewer-copy-image",
                        "icons/copy.svg",
                        None,
                        Message::CopyImage,
                        Some(crate::shortcuts::Command::Copy.label(cx.i18n()).into()),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.copy_image(cx))),
                )
            })
            .when(self.fullscreen_capable(), |bar| {
                bar.child(
                    title_button(
                        "viewer-fullscreen",
                        "icons/maximize-2.svg",
                        None,
                        Message::ViewerFullscreen,
                        Some(crate::shortcuts::key_label("f11", cx.i18n()).into()),
                        false,
                        cx,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.toggle_preview_fullscreen(window, cx)
                        }),
                    ),
                )
            })
    }

    pub(super) fn detach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.detached {
            if let Some(handle) = self.detached_window {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
            return;
        }
        let viewer = cx.entity();
        let owner = self.owner.clone();
        let title = cx.i18n().text(Message::ViewerTitle);
        let bounds = Bounds::new(
            window.bounds().origin + point(px(40.0), px(40.0)),
            size(px(900.0), px(650.0)),
        );
        cx.defer(move |cx| {
            if owner.upgrade().is_none() {
                return;
            }
            let result = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(super::super::tool_geometry::restore_sized(
                        "icons/eye.svg",
                        bounds,
                        cx,
                    )),
                    is_resizable: true,
                    is_minimizable: true,
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    // Like search windows, keep a native top-level window so
                    // the detached Viewer has its own taskbar entry.
                    // Only this window paints the player from its first frame;
                    // otherwise both windows would claim it in turn.
                    viewer.update(cx, |viewer, _| viewer.detached = true);
                    cx.new(|cx| {
                        let mut subscriptions = Vec::new();
                        let weak_viewer = viewer.downgrade();
                        subscriptions.push(cx.on_release(move |_, cx| {
                            // The tab and its pane remain the owner of this Viewer.
                            // Stop the secondary surface before restoring inline rendering.
                            // The Viewer opened by Space has no tab: it goes with the window.
                            let window_viewer = weak_viewer.update(cx, |viewer, cx| {
                                viewer.fullscreen_pending = false;
                                viewer.close_fullscreen_controls(cx);
                                viewer.close_overlay(cx);
                                viewer.fullscreen_temporary = false;
                                viewer.detached = false;
                                viewer.detached_window = None;
                                viewer.suspend_media();
                                viewer.focus_pending = true;
                                viewer.blocked = viewer
                                    .owner
                                    .upgrade()
                                    .is_some_and(|owner| owner.read(cx).dragging_tab.is_some());
                                cx.notify();
                                (viewer.tab_id == super::WINDOW_VIEWER)
                                    .then(|| viewer.owner.clone())
                            });
                            if let Ok(Some(owner)) = window_viewer {
                                cx.defer(move |cx| {
                                    let _ =
                                        owner.update(cx, |app, cx| app.forget_viewer_window(cx));
                                });
                            }
                        }));
                        if let Some(owner) = owner.upgrade() {
                            subscriptions.push(cx.observe_release_in(
                                &owner,
                                window,
                                |_, _, window, cx| {
                                    tool_window::close_transients(window, cx);
                                    window.remove_window();
                                },
                            ));
                        }
                        tool_window::install_icon("icons/eye.svg", window);
                        window.on_window_should_close(cx, |window, cx| {
                            super::media_overlay::release_surface_overlays(window);
                            tool_window::close_transients(window, cx);
                            true
                        });
                        ViewerWindow {
                            viewer: viewer.clone(),
                            title: SharedString::default(),
                            _subscriptions: subscriptions,
                        }
                    })
                },
            );
            match result {
                Ok(handle) => {
                    viewer.update(cx, |viewer, cx| {
                        viewer.detached = true;
                        viewer.detached_window = Some(handle);
                        viewer.focus_pending = true;
                        // The secondary window's first paint moves the player
                        // there (see `place_media`), keeping its position.
                        viewer.blocked = false;
                        cx.notify();
                    });
                }
                Err(error) => {
                    viewer.update(cx, |viewer, cx| {
                        viewer.detached = false;
                        cx.notify();
                    });
                    log::error!("Cannot detach Viewer: {error}");
                }
            }
        });
    }
}

impl Render for ViewerWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(owner) = self.viewer.read(cx).owner.upgrade() {
            window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        }
        let theme = *cx.theme();
        // The file name titles the window; its full path stays in a tooltip.
        let file = self
            .viewer
            .read(cx)
            .file
            .as_ref()
            .map(|file| (file.name.clone(), file.path.clone()));
        let title: SharedString = file
            .as_ref()
            .map(|(name, _)| name.clone().into())
            .unwrap_or_else(|| cx.i18n().text(Message::ViewerTitle));
        if self.title != title {
            window.set_window_title(title.as_ref());
            self.title = title.clone();
        }
        // The title bar carries the Viewer's actions; no action bar remains.
        let options = self
            .viewer
            .update(cx, |viewer, cx| viewer.render_window_actions(window, cx));
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(theme.active_background)
            .when(window.is_fullscreen(), |root| root.bg(rgb(0x000000)))
            .text_color(theme.text)
            .font_family("Inter")
            .font_weight(FontWeight::NORMAL)
            .text_size(rems(0.8125))
            .when(!window.is_fullscreen(), |root| {
                root.child(tool_window::header_with_title_tooltip(
                    "icons/eye.svg",
                    title,
                    file.map(|(_, path)| path.into()),
                    window,
                    true,
                    cx,
                    Some(options.into_any_element()),
                    close,
                ))
            })
            // An absolute box gives the Viewer a definite size: percentage
            // heights inside a flex item would follow the image's natural size.
            .child(
                div().flex_1().min_h_0().relative().child(
                    div()
                        .absolute()
                        .inset_0()
                        .size_full()
                        .child(self.viewer.clone()),
                ),
            );
        crate::components::client_decorations::frame(root, theme.border, window, cx)
    }
}
