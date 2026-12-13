use super::{content::Content, markdown::is_markdown, render::bar_button, Viewer};
use crate::ui::i18n::{I18nContext, Message};
use gpui::{prelude::*, *};

impl Viewer {
    fn toggle_autoplay(&mut self, cx: &mut Context<Self>) {
        self.media_autoplay = !self.media_autoplay;
        let enabled = self.media_autoplay;
        if let Some(owner) = self.owner.upgrade() {
            owner.update(cx, |app, cx| {
                app.config.viewer_media_autoplay = enabled;
                app.save_preferences(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(super) fn sync_display_options(
        &mut self,
        rendered: bool,
        highlighting: bool,
        cx: &mut Context<Self>,
    ) {
        let reload = self.markdown_rendered != rendered
            && self
                .file
                .as_ref()
                .is_some_and(|file| is_markdown(&file.path));
        self.markdown_rendered = rendered;
        self.syntax_highlighting = highlighting;
        if reload {
            self.load_current(cx);
        }
    }

    fn set_display(&mut self, rendered: bool, highlighting: bool, cx: &mut Context<Self>) {
        self.sync_display_options(rendered, highlighting, cx);
        if let Some(owner) = self.owner.upgrade() {
            owner.update(cx, |app, cx| {
                app.config.viewer_markdown_rendered = rendered;
                app.config.viewer_syntax_highlighting = highlighting;
                app.save_preferences(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// One of the Rendered and Code segments: the current mode is filled.
    fn markdown_mode_segment(&self, rendered: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, icon, label, tooltip) = if rendered {
            (
                "viewer-markdown-rendered",
                "icons/eye.svg",
                Message::ViewerRendered,
                Message::ViewerShowRendered,
            )
        } else {
            (
                "viewer-markdown-code",
                "icons/code.svg",
                Message::ViewerCode,
                Message::ViewerShowCode,
            )
        };
        bar_button(
            id,
            icon,
            Some(cx.i18n().text(label)),
            cx.i18n().text(tooltip),
            self.markdown_rendered == rendered,
            cx,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if this.markdown_rendered != rendered {
                    this.set_display(rendered, this.syntax_highlighting, cx);
                }
            }),
        )
    }

    pub(super) fn render_display_options(&self, cx: &mut Context<Self>) -> Div {
        let markdown = self
            .file
            .as_ref()
            .is_some_and(|file| is_markdown(&file.path));
        div()
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .when(self.native_media, |bar| {
                bar.child(
                    bar_button(
                        "viewer-autoplay",
                        "icons/play.svg",
                        Some(cx.i18n().text(Message::ViewerAutoplay)),
                        cx.i18n().text(if self.media_autoplay {
                            Message::ViewerDisableAutoplay
                        } else {
                            Message::ViewerEnableAutoplay
                        }),
                        self.media_autoplay,
                        cx,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.toggle_autoplay(cx)),
                    ),
                )
            })
            // Markdown source in Code mode is a text file too.
            .when(
                matches!(&self.content, Content::Text(text) if text.has_highlighting()),
                |bar| {
                    let target = if self.syntax_highlighting {
                        Message::ViewerDisableHighlighting
                    } else {
                        Message::ViewerEnableHighlighting
                    };
                    bar.child(
                        bar_button(
                            "viewer-syntax-mode",
                            "icons/file-code.svg",
                            Some(cx.i18n().text(Message::ViewerHighlighted)),
                            cx.i18n().text(target),
                            self.syntax_highlighting,
                            cx,
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.set_display(
                                    this.markdown_rendered,
                                    !this.syntax_highlighting,
                                    cx,
                                )
                            }),
                        ),
                    )
                },
            )
            // Last, so the segments keep their place when the highlighting
            // button comes and goes.
            .when(markdown, |bar| {
                bar.child(self.markdown_mode_segment(true, cx))
                    .child(self.markdown_mode_segment(false, cx))
            })
    }
}
