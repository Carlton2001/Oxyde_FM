use super::Viewer;
use crate::ui::{
    components::tool_window,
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

impl Viewer {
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
                    app_id: Some(crate::ui::APP_ID.into()),
                    window_decorations: crate::ui::window_decorations(),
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
                                viewer.blocked = viewer.owner.upgrade().is_some_and(|owner| {
                                    let app = owner.read(cx);
                                    app.settings_open || app.dragging_tab.is_some()
                                });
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
        // The title bar carries the display options; no action bar remains.
        let options = self
            .viewer
            .update(cx, |viewer, cx| viewer.render_display_options(cx));
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(theme.active_background)
            .when(window.is_fullscreen(), |root| root.bg(rgb(0x000000)))
            .text_color(theme.text)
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
                    |window, cx| {
                        super::media_overlay::release_surface_overlays(window);
                        tool_window::close_transients(window, cx);
                        window.remove_window();
                    },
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
        crate::ui::components::client_decorations::frame(root, theme.border, window, cx)
    }
}
