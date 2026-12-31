//! The blocks drawn as panels, MDen's way: code with its language and copy
//! button, table rows in a rounded grid, folding headers, images and alert titles.
use super::{
    frame::LINE_HEIGHT,
    inline::{Inline, MONOSPACE},
    parse::{Align, Block, Image, Width},
};
use crate::{
    app::viewer::Viewer,
    components::tooltip::{NativeTooltipExt, Tooltip},
    i18n::{I18nContext, Message},
    theme::{OxydeTheme, ThemeContext},
};
use gpui::{prelude::*, *};
use pulldown_cmark::{Alignment, BlockQuoteKind};
use std::sync::Arc;

const CORNER: Rems = rems(0.375);
const RULE: Rems = rems(0.0625);
/// Blocks of code, a step under the body text.
const CODE_SIZE: Rems = rems(0.75);

/// Text selection on a block's laid-out text.
pub(super) fn selectable(
    element: Stateful<Div>,
    index: usize,
    layout: TextLayout,
    handle: &WeakEntity<Viewer>,
) -> Stateful<Div> {
    let (press, drag) = (handle.clone(), handle.clone());
    let press_layout = layout.clone();
    element
        .cursor(CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            let offset = press_layout
                .index_for_position(event.position)
                .unwrap_or_else(|offset| offset);
            let _ = press.update(cx, |this, cx| {
                this.markdown_pointer(
                    index,
                    offset,
                    true,
                    event.modifiers.shift,
                    event.click_count,
                    cx,
                )
            });
        })
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                let offset = layout
                    .index_for_position(event.position)
                    .unwrap_or_else(|offset| offset);
                let _ = drag.update(cx, |this, cx| {
                    this.markdown_pointer(index, offset, false, false, 1, cx)
                });
            }
        })
}

/// A code block: its language and copy button over the code.
pub(super) fn code(
    index: usize,
    language: Option<&str>,
    text: AnyElement,
    copy: AnyElement,
    theme: &OxydeTheme,
    cx: &App,
) -> Div {
    div()
        .w_full()
        .rounded(CORNER)
        .border(RULE)
        .border_color(theme.border)
        .bg(theme.text.opacity(0.05))
        .px(rems(1.0))
        .pt(rems(0.5))
        .pb(rems(0.75))
        .text_size(CODE_SIZE)
        .line_height(rems(1.125))
        .child(
            div()
                .id(("viewer-markdown-code-header", index))
                .flex()
                .items_center()
                .justify_between()
                .mb(rems(0.25))
                .text_size(rems(0.6875))
                .text_color(theme.text_muted)
                .child(language.map_or_else(
                    || cx.i18n().text(Message::MarkdownPlainText),
                    |language| language.to_owned().into(),
                ))
                .child(copy),
        )
        .child(div().font_family(MONOSPACE).child(text))
}

/// The copy button of a code block or a table; a check replaces its icon for
/// a moment after a copy.
pub(super) fn copy_button(
    index: usize,
    source: impl Fn() -> String + 'static,
    done: bool,
    handle: &WeakEntity<Viewer>,
    cx: &App,
) -> Stateful<Div> {
    let theme = *cx.theme();
    let copy = handle.clone();
    div()
        .id(("viewer-markdown-copy", index))
        .size(rems(1.75))
        // The block shows a text cursor; its button keeps the arrow.
        .cursor(CursorStyle::Arrow)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(CORNER)
        .hover(move |style| style.bg(theme.control_hover))
        .fixed_tooltip(Tooltip::text(cx.i18n().text(Message::Copy)))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            // Never starts a text selection under the button.
            cx.stop_propagation();
            cx.write_to_clipboard(ClipboardItem::new_string(source()));
            let _ = copy.update(cx, |this, cx| this.show_code_copied(index, cx));
        })
        .child(
            svg()
                .path(if done {
                    "icons/check.svg"
                } else {
                    "icons/copy.svg"
                })
                .size(rems(0.875))
                .text_color(if done { theme.success_text } else { theme.text }),
        )
}

/// Where a table row sits in its table.
pub(super) struct RowPlace {
    pub(super) header: bool,
    pub(super) last: bool,
    /// Body rows counted from one; every other one is shaded.
    pub(super) number: usize,
}

/// A table row: cells in a fine grid, the header shaded and bold.
pub(super) fn table_row(
    block: &Block,
    alignments: &Arc<[Alignment]>,
    place: RowPlace,
    handle: &WeakEntity<Viewer>,
    theme: &OxydeTheme,
) -> Div {
    let text = block.text.strip_suffix('\t').unwrap_or(&block.text);
    let mut offset = 0;
    let cells = text.split('\t').enumerate().map(|(column, cell)| {
        let start = offset;
        offset += cell.len() + 1;
        let alignment = alignments.get(column).copied().unwrap_or(Alignment::None);
        let (_, element) = Inline::new(cell, start, &block.spans, &block.links, None, theme)
            .build(("viewer-markdown-cell", column), handle);
        div()
            .flex_1()
            .min_w_0()
            .px(rems(0.75))
            .py(rems(0.375))
            .when(column > 0, |cell| {
                cell.border_l(RULE).border_color(theme.border)
            })
            .when(alignment == Alignment::Center, |cell| cell.text_center())
            .when(alignment == Alignment::Right, |cell| cell.text_right())
            .child(element)
    });
    div()
        .w_full()
        .flex()
        .border_l(RULE)
        .border_r(RULE)
        .border_t(RULE)
        .border_color(theme.border)
        .when(place.header, |row| {
            row.rounded_tl(CORNER)
                .rounded_tr(CORNER)
                .bg(theme.accent.opacity(0.12))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!place.header && place.number.is_multiple_of(2), |row| {
            row.bg(theme.text.opacity(0.035))
        })
        .when(place.last, |row| {
            row.border_b(RULE).rounded_bl(CORNER).rounded_br(CORNER)
        })
        .children(cells)
}

/// An image at its natural size at most, or at the width the HTML asks.
pub(super) fn image(picture: &Image, loaded: Option<Arc<RenderImage>>) -> Div {
    let frame = div().w_full().flex().map(|frame| match picture.align {
        Align::Left => frame.justify_start(),
        Align::Center => frame.justify_center(),
        Align::Right => frame.justify_end(),
    });
    let Some(loaded) = loaded else {
        return frame;
    };
    let size = loaded.size(0);
    let natural = size.width.0 as f32;
    let ratio = natural / (size.height.0 as f32).max(1.0);
    let element = div()
        .max_w_full()
        .aspect_ratio(ratio)
        .map(|element| match picture.width {
            Some(Width::Pixels(width)) => element.w(px(width)),
            Some(Width::Percent(percent)) => element.w(relative(percent.min(100.0) / 100.0)),
            None => element.w_full().max_w(px(natural)),
        })
        .child(img(loaded).size_full().object_fit(ObjectFit::Contain));
    frame.child(element)
}

/// A `<details>` summary or the front matter's title, with its chevron.
pub(super) fn fold_header(
    id: impl Into<ElementId>,
    label: SharedString,
    open: bool,
    theme: &OxydeTheme,
) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(rems(0.5))
        .rounded(rems(0.25))
        .line_height(LINE_HEIGHT)
        .hover(move |style| style.bg(hover))
        .child(
            svg()
                .path(if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                })
                .size(rems(1.0))
                .flex_none()
                .text_color(theme.text_muted),
        )
        .child(label)
}

/// The front matter: a folded panel showing its source in monospace.
pub(super) fn metadata(header: Stateful<Div>, contents: Option<&str>, theme: &OxydeTheme) -> Div {
    div()
        .w_full()
        .rounded(CORNER)
        .bg(theme.text.opacity(0.05))
        .child(header.px(rems(1.0)).py(rems(0.5)))
        .when_some(contents, |panel, contents| {
            panel.child(
                div()
                    .px(rems(1.0))
                    .pb(rems(1.0))
                    .text_size(CODE_SIZE)
                    .text_color(theme.text_muted)
                    .font_family(MONOSPACE)
                    .child(contents.to_owned()),
            )
        })
}

/// The icon, color and title GitHub gives each alert kind.
pub(super) fn alert_style(
    alert: BlockQuoteKind,
    theme: &OxydeTheme,
) -> (&'static str, Hsla, Message) {
    // GitHub's hues, from palettes that already keep apart from the accent and
    // follow the color vision setting: blue, green, violet, yellow, red.
    match alert {
        BlockQuoteKind::Note => (
            "icons/info.svg",
            theme.file_icons.code,
            Message::MarkdownNote,
        ),
        BlockQuoteKind::Tip => (
            "icons/lightbulb.svg",
            theme.success_text,
            Message::MarkdownTip,
        ),
        BlockQuoteKind::Important => (
            "icons/message-square-exclamation-point.svg",
            theme.file_icons.audio,
            Message::MarkdownImportant,
        ),
        BlockQuoteKind::Warning => (
            "icons/triangle-exclamation-point.svg",
            theme.warning_text,
            Message::MarkdownWarning,
        ),
        BlockQuoteKind::Caution => (
            "icons/octagon-exclamation-point.svg",
            theme.error,
            Message::MarkdownCaution,
        ),
    }
}

/// An alert's title line: its icon and name in its color.
pub(super) fn alert_title(alert: BlockQuoteKind, theme: &OxydeTheme, cx: &App) -> Div {
    let (icon, color, title) = alert_style(alert, theme);
    div()
        .flex()
        .items_center()
        .gap(rems(0.5))
        .text_size(rems(0.75))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(
            svg()
                .path(icon)
                .size(rems(1.0))
                .flex_none()
                .text_color(color),
        )
        .child(cx.i18n().text(title))
}
