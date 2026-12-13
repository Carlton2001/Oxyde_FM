//! A PDF's pages in a virtualized list. Selectable pages draw the selection over
//! their pixels and record where they lie, for hit testing.
use crate::ui::{
    app::viewer::{content::Content, content_render::wrapping, Viewer},
    i18n::{I18nContext, Message},
    theme::ThemeContext,
};
use gpui::{prelude::*, *};

impl Viewer {
    pub(in crate::ui::app::viewer) fn render_pdf(
        &self,
        pdf: &super::Pdf,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *cx.theme();
        let handle = cx.entity().downgrade();
        let sizes = pdf.sizes.clone();
        let selectable = pdf.selectable;
        let frames = pdf.selection.frames.clone();
        let body = list(pdf.list.clone(), move |index, _, cx| {
            let (width, height) = sizes.get(index).copied().unwrap_or((1.0, 1.0));
            let (image, failed, highlights, lines) = handle
                .update(cx, |this, cx| {
                    this.request_pdf_page(index, cx);
                    match &this.content {
                        Content::Pdf(pdf) => (
                            pdf.pages.get(&index).cloned(),
                            pdf.failed.contains(&index),
                            pdf.highlights(index),
                            pdf.lines(index),
                        ),
                        _ => (None, false, Vec::new(), Vec::new()),
                    }
                })
                .unwrap_or_default();
            let page = div()
                .relative()
                .w_full()
                .max_w(px(width * 2.0))
                .aspect_ratio(width / height)
                .bg(theme.surface)
                .shadow_sm();
            let page = match (image, failed) {
                (Some(image), _) => {
                    page.child(img(image).size_full().object_fit(ObjectFit::Contain))
                }
                (None, true) => page
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.text_muted)
                    .p(rems(1.0))
                    .child(wrapping(cx.i18n().text(Message::PreviewUnavailable))),
                (None, false) => page,
            };
            let band = |side: [f32; 4]| {
                div()
                    .absolute()
                    .left(relative(side[0]))
                    .top(relative(side[1]))
                    .w(relative(side[2] - side[0]))
                    .h(relative(side[3] - side[1]))
            };
            let page = page
                .children(
                    highlights
                        .into_iter()
                        .map(|side| band(side).bg(theme.accent.opacity(0.35))),
                )
                // The I-beam over text only, as in PDF readers.
                .children(
                    lines
                        .into_iter()
                        .map(|side| band(side).cursor(CursorStyle::IBeam)),
                );
            let item = div()
                .w_full()
                .px(rems(1.0))
                .pb(rems(0.75))
                .flex()
                .justify_center();
            if !selectable {
                return item.child(page).into_any_element();
            }
            let frames = frames.clone();
            let (press, drag) = (handle.clone(), handle.clone());
            item.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                let _ = press.update(cx, |this, cx| {
                    this.pdf_pointer(
                        index,
                        event.position,
                        true,
                        event.modifiers.shift,
                        event.click_count,
                        cx,
                    )
                });
            })
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let _ = drag.update(cx, |this, cx| {
                        this.pdf_pointer(index, event.position, false, false, 1, cx)
                    });
                }
            })
            .child(
                page.child(
                    canvas(
                        move |bounds, _, _| {
                            frames.borrow_mut().insert(index, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
            )
            .into_any_element()
        })
        .size_full()
        .py(rems(1.0));
        if !selectable {
            return body.into_any_element();
        }
        div()
            .size_full()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.pdf_pointer_released()),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.pdf_pointer_released()),
            )
            .child(self.selection_drag_listener(cx))
            .child(body)
            .into_any_element()
    }
}
