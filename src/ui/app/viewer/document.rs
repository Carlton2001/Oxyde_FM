//! A Markdown document of Oxyde's own, drawn as the Viewer draws a Markdown file:
//! the keyboard shortcuts the settings list.
use super::{content::Content, markdown::Markdown, Viewer};
use crate::ui::app::OxydeApp;
use gpui::{prelude::*, *};

impl Viewer {
    /// Shows `source`, rendered, and follows no selection.
    pub(crate) fn document(owner: &Entity<OxydeApp>, source: &str, cx: &mut Context<Self>) -> Self {
        let mut viewer = Self::blank(
            owner,
            String::new(),
            (true, false, false),
            Default::default(),
            cx,
        );
        viewer.document = true;
        viewer.content = Content::Markdown(Markdown::parsed(source));
        viewer
    }

    /// The keys that scroll the document, Up, Down, the pages, Home and End; true
    /// when it took the key.
    pub(crate) fn document_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        self.content_key(keystroke, cx)
    }

    pub(super) fn render_document(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let body = self.render_markdown(cx);
        div()
            .id("viewer-document")
            .size_full()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(self.with_scrollbar(body, cx)),
            )
            .into_any_element()
    }
}
