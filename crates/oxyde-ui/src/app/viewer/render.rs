use super::Viewer;
use crate::{
    components::tooltip::{NativeTooltipExt, Tooltip},
    i18n::{I18nContext, Message},
    theme::ThemeContext,
};
use gpui::{prelude::*, *};

pub(super) fn icon_button(
    id: &'static str,
    icon: &'static str,
    label: Message,
    enabled: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = *cx.theme();
    div()
        .id(id)
        .size(rems(2.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_color(theme.text)
        .when(enabled, |button| {
            button.hover(move |style| style.bg(theme.control_hover))
        })
        .fixed_tooltip(Tooltip::text(cx.i18n().text(label)))
        .child(
            svg()
                .path(icon)
                .size(rems(1.0))
                .text_color(theme.text)
                .when(!enabled, |icon| icon.opacity(0.35)),
        )
}

/// Toolbar button with the explorer navigation bar's metrics.
pub(super) fn bar_button(
    id: &'static str,
    icon: &'static str,
    label: Option<SharedString>,
    tooltip: SharedString,
    active: bool,
    cx: &App,
) -> Stateful<Div> {
    use crate::elements::bar_button;
    let theme = *cx.theme();
    bar_button::fill(
        bar_button::cell(id, crate::style::NAV_BAR_HEIGHT),
        true,
        active,
        theme,
    )
    .text_color(theme.text)
    .fixed_tooltip(Tooltip::text(tooltip))
    .child(bar_button::icon(
        icon,
        bar_button::icon_color(true, active, theme),
    ))
    .when_some(label, |button, label| {
        bar_button::labelled(button, rems(0.375))
            .text_size(rems(0.8125))
            .child(label)
    })
}

impl Viewer {
    /// Radii of the bottom left and right corners, wherever the surface is drawn.
    fn bottom_corners(&self, window: &Window, cx: &App) -> (Pixels, Pixels) {
        if window
            .window_handle()
            .downcast::<super::window::ViewerWindow>()
            .is_some()
        {
            let corners = crate::components::client_decorations::inner_corners(window);
            return (corners.bottom_left, corners.bottom_right);
        }
        let corner = self.owner.upgrade().map_or(px(0.0), |owner| {
            let app = owner.read(cx);
            app.state
                .pane_of_tab(&self.tab_id)
                .map_or(px(0.0), |pane| app.pane_corner(&pane))
        });
        (px(0.0), corner)
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.document {
            return self.render_document(cx);
        }
        // A shared Viewer may be drawn by both windows. Only the secondary window
        // renders its preview and native player while detached.
        if self.detached
            && window
                .window_handle()
                .downcast::<super::window::ViewerWindow>()
                .is_none()
        {
            return self.render_detached(window, cx).into_any_element();
        }
        if self.fullscreen_pending && self.detached {
            self.fullscreen_pending = false;
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
        if self.focus_pending {
            self.focus_pending = false;
            window.focus(&self.focus, cx);
        }
        if !matches!(self.content, super::content::Content::Image(..)) {
            use raw_window_handle::HasWindowHandle;
            if let Ok(handle) = HasWindowHandle::window_handle(window) {
                crate::platform::platform().viewer_image_cursor(handle.as_raw(), false, false);
            }
        }
        let theme = *cx.theme();
        // Set again by the notice that offers to open the file, if it is drawn.
        self.open_offered.set(false);

        let failed = self
            .media
            .as_ref()
            .is_some_and(|media| media.control.status() == crate::platform::MEDIA_FAILED);
        self.enable_fullscreen_controls(
            window.is_fullscreen() && self.native_media && !self.audio && !failed && !self.blocked,
            cx,
        );
        let overlay = self.render_overlay(window, failed, cx);
        let current = self.file.as_ref();
        let title = current.map(|file| file.name.clone()).unwrap_or_default();
        let (corner_left, corner_right) = self.bottom_corners(window, cx);
        // Pictures go on black in fullscreen; text keeps the theme's colors.
        let black = window.is_fullscreen()
            && (matches!(self.content, super::content::Content::Image(..))
                || (self.native_media && !self.audio));
        let surface = div()
            .id("viewer-surface")
            .rounded_bl(corner_left)
            .rounded_br(corner_right)
            .size_full()
            .relative()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme.darkest_background())
            .when(black, |surface| surface.bg(rgb(0x000000)))
            .text_color(theme.text)
            .text_size(rems(0.8125))
            .track_focus(&self.focus)
            .key_context("Viewer")
            // Docked, a press on a picture or its toolbar leaves the keyboard to the
            // explorer; a text needs it for its selection.
            .capture_any_mouse_down(cx.listener(|this, _, window, _| {
                if !this.detached && this.shows_image() {
                    window.prevent_default();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.controls_pointer_moved(event.position, cx);
                this.overlay_pointer_moved(Some(event.position), cx);
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.overlay_pointer_left(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.activate(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && window.is_fullscreen() {
                    this.exit_fullscreen(window, cx);
                    cx.stop_propagation();
                    return;
                }
                // Only the Viewer's own window draws this surface while detached.
                if this.detached && this.window_key(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.modifiers.secondary(cx)
                    && !event.keystroke.modifiers.alt
                    && (this.text_shortcut(event.keystroke.key.as_str(), cx)
                        || this.markdown_shortcut(event.keystroke.key.as_str(), cx)
                        || this.pdf_shortcut(event.keystroke.key.as_str(), cx)
                        || this.image_shortcut(event.keystroke.key.as_str(), cx))
                {
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.modifiers.control || event.keystroke.modifiers.alt {
                    return;
                }
                if this.content_key(&event.keystroke, cx) {
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.modifiers.shift {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "left" => this.step(false, cx),
                    "right" => this.step(true, cx),
                    "space" => this.toggle_media(cx),
                    // The keyboard's way to the « Open » button of an unavailable file.
                    "enter" if this.open_offered.get() => this.open_in_application(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .when(!window.is_fullscreen() && !self.detached, |surface| {
                surface.child(self.render_action_bar(title, cx))
            })
            .child(
                // Content fills the remaining space; its rail reaches the pane's right edge.
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            if this.open_text_menu(event.position, window, cx) {
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            // Every press in an edge band skips, so quick clicks never toggle fullscreen.
                            if this.overlay_click(event.position, cx) {
                                cx.stop_propagation();
                                return;
                            }
                            if event.click_count == 2 && this.fullscreen_capable() {
                                this.toggle_preview_fullscreen(window, cx);
                                cx.stop_propagation();
                            }
                        }),
                    )
                    // Resolve percentage heights against the remaining viewport,
                    // rather than letting intrinsic image dimensions size this flex item.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .size_full()
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .min_w_0()
                            .map(|content| {
                                if self.native_media && !self.audio && !failed {
                                    content.child(self.render_video(window, cx))
                                } else if self.native_media {
                                    let handle = cx.entity().downgrade();
                                    content
                                        .relative()
                                        .items_center()
                                        .justify_center()
                                        .when(self.audio, |content| {
                                            content.child(self.render_audio(window, cx))
                                        })
                                        .when(failed && !self.audio, |content| {
                                            content.child(self.render_unavailable_file(cx))
                                        })
                                        .child(
                                            canvas(
                                                |bounds, _, _| bounds,
                                                move |_, bounds, window, cx| {
                                                    let _ = handle.update(cx, |this, cx| {
                                                        this.place_media(bounds, window, cx)
                                                    });
                                                },
                                            )
                                            .absolute()
                                            .size_full(),
                                        )
                                } else {
                                    content.child({
                                        let body = self.render_content(window, cx);
                                        // The tree draws its rail beside its rows, under its summary band.
                                        if matches!(self.content, super::content::Content::Tree(_))
                                        {
                                            body
                                        } else {
                                            self.with_scrollbar(body, cx)
                                        }
                                    })
                                }
                            }),
                    )
                    .child(overlay)
                    .when(!self.shows_image(), |content| {
                        content.children(self.render_notice(rems(1.0), cx))
                    }),
            );
        self.render_text_menu(surface, window, cx)
            .into_any_element()
    }
}

impl Viewer {
    /// The file name leads in the primary text color.
    fn render_file_title(&self, title: String, cx: &App) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(cx.theme().text)
            .child(title)
    }

    fn render_action_bar(&self, title: String, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        div()
            .h(crate::style::NAV_BAR_HEIGHT)
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .pl(rems(0.5))
            .bg(theme.surface)
            .border_b(rems(0.0625))
            .border_color(theme.border)
            // The buttons' cells close the bar at its right edge.
            .child(self.render_file_title(title, cx).mr(rems(0.5)))
            .child(self.render_display_options(cx))
            .when(self.shows_image(), |bar| {
                bar.child(
                    bar_button(
                        "viewer-copy-image",
                        "icons/copy.svg",
                        None,
                        cx.i18n().text(Message::CopyImage),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.copy_image(cx))),
                )
            })
            .when(!self.detached && self.detachable(cx), |bar| {
                bar.child(
                    bar_button(
                        "viewer-detach",
                        "icons/external-link.svg",
                        None,
                        cx.i18n().text(Message::ViewerDetach),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.detach(window, cx))),
                )
            })
    }

    /// Whether a window of its own would show anything: not with no file, nor for a
    /// file without preview or whose video cannot play. A folder or archive overview
    /// has nothing to gain from it either. Loading keeps the button, so that it does
    /// not flicker while browsing.
    fn detachable(&self, cx: &App) -> bool {
        use super::content::Content;
        if self.file.is_none() {
            return false;
        }
        if self.native_media {
            // A failed audio player keeps its card; a failed video shows only a notice.
            return self.audio
                || !self
                    .media
                    .as_ref()
                    .is_some_and(|media| media.control.status() == crate::platform::MEDIA_FAILED);
        }
        match &self.content {
            Content::None | Content::Unavailable | Content::Tree(_) => false,
            Content::Preview(preview) => !preview.read(cx).file_unavailable(),
            _ => true,
        }
    }

    fn render_detached(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let (_, corner) = self.bottom_corners(window, cx);
        div()
            .rounded_br(corner)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.darkest_background())
            .text_color(theme.text_muted)
            .text_size(rems(0.8125))
            .child(self.render_action_bar(String::new(), cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(rems(0.5))
                    .p(rems(1.0))
                    .child(super::content_render::wrapping(
                        cx.i18n().text(Message::ViewerDetached),
                    ))
                    .child(
                        icon_button(
                            "viewer-show-window",
                            "icons/external-link.svg",
                            Message::ViewerShowWindow,
                            true,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.detach(window, cx))),
                    ),
            )
    }
}
