//! A block's place in the reading column: the panels of the quotes around it
//! and, for a list item's first block, its marker column. Lists and quotes
//! stay flat blocks; each block draws its own share of their frames.
use super::parse::{Block, Container, Kind, Marker};
use crate::theme::OxydeTheme;
use gpui::{prelude::*, *};
use pulldown_cmark::BlockQuoteKind;

/// Body text, in rem: the interface's own size. Headings, code, spacing and the column keep
/// MDen's proportions to it.
pub(super) const BODY: f32 = 0.8125;
pub(super) const TEXT_SIZE: Rems = rems(BODY);
/// The reading column, centered.
pub(super) const COLUMN_WIDTH: Rems = rems(48.75);
const COLUMN_PADDING: f32 = 1.5;
/// Marker columns, in rem: a bullet or a box, a number.
const BULLET_COLUMN: f32 = 1.5;
const NUMBER_COLUMN: f32 = 2.25;
/// A quote's rule and its inner margins.
const QUOTE_RULE: f32 = 0.25;
const QUOTE_LEFT: f32 = 1.0;
const QUOTE_RIGHT: f32 = 0.5;
const QUOTE_EDGE: f32 = 0.75;
/// Space left outside a quote's panel, above and below.
const QUOTE_GAP: f32 = 0.25;
const CORNER: f32 = 0.375;
pub(super) const LINE_HEIGHT: Rems = rems(1.3125);

fn quote_id(container: &Container) -> Option<u32> {
    match container {
        Container::Quote { id, .. } => Some(*id),
        Container::Item { .. } => None,
    }
}

fn shares_quote(block: Option<&Block>, id: u32) -> bool {
    block.is_some_and(|block| {
        block
            .containers
            .iter()
            .any(|container| quote_id(container) == Some(id))
    })
}

/// The rule and tint of a quote: the alert's color, or the muted text's.
pub(super) fn quote_colors(alert: Option<BlockQuoteKind>, theme: &OxydeTheme) -> (Hsla, Hsla) {
    match alert {
        Some(alert) => {
            let color = super::panels::alert_style(alert, theme).1;
            (color, color.opacity(0.08))
        }
        None => (theme.text_muted, theme.text.opacity(0.035)),
    }
}

/// Places `content` in the column, after its containers' offsets.
pub(super) fn row(
    block: &Block,
    previous: Option<&Block>,
    next: Option<&Block>,
    content: AnyElement,
    theme: &OxydeTheme,
) -> AnyElement {
    let mut left = COLUMN_PADDING;
    let mut right = COLUMN_PADDING;
    let (mut top, mut bottom) = (0.0, 0.0);
    let mut layers = Vec::new();
    for container in block.containers.iter() {
        match *container {
            Container::Item { ordered } => {
                left += if ordered {
                    NUMBER_COLUMN
                } else {
                    BULLET_COLUMN
                };
            }
            Container::Quote { id, alert } => {
                let first = !shares_quote(previous, id);
                let last = !shares_quote(next, id);
                let (rule, tint) = quote_colors(alert, theme);
                let corner = rems(CORNER);
                // Apart from a quote just before or after, inside the outer ones' margins.
                let above = if first { top + QUOTE_GAP } else { 0.0 };
                let below = if last { bottom + QUOTE_GAP } else { 0.0 };
                layers.push(
                    div()
                        .absolute()
                        .top(rems(above))
                        .bottom(rems(below))
                        .left(rems(left))
                        .right(rems(right))
                        .border_l(rems(QUOTE_RULE))
                        .border_color(rule)
                        .bg(tint)
                        .when(first, |layer| layer.rounded_tl(corner).rounded_tr(corner))
                        .when(last, |layer| layer.rounded_bl(corner).rounded_br(corner)),
                );
                if first {
                    top += QUOTE_EDGE;
                }
                if last {
                    bottom += QUOTE_EDGE;
                }
                left += QUOTE_LEFT;
                right += QUOTE_RIGHT;
            }
        }
    }
    let item = matches!(block.containers.last(), Some(Container::Item { .. }));
    let padding = if item { ITEM_PADDING } else { PADDING };
    // A table's rows touch: only its first and last take the block's space.
    let (padding_top, padding_bottom) = match block.kind {
        Kind::TableRow(header, _) => {
            let follows = matches!(next.map(|next| &next.kind), Some(Kind::TableRow(false, _)));
            (
                if header { padding } else { 0.0 },
                if follows { 0.0 } else { padding },
            )
        }
        _ => (padding, padding),
    };
    let marker = block.marker.filter(|_| item).map(|marker| {
        let width = match block.containers.last() {
            Some(Container::Item { ordered: true }) => NUMBER_COLUMN,
            _ => BULLET_COLUMN,
        };
        let symbol = match marker {
            Marker::Bullet => "•".into_any_element(),
            Marker::Number(number) => format!("{number}.").into_any_element(),
            Marker::Task(checked) => {
                crate::elements::checkbox::checkbox(*theme, checked, false).into_any_element()
            }
        };
        div()
            .absolute()
            .left(rems(left - width))
            .top(rems(padding + top))
            .w(rems(width))
            .h(LINE_HEIGHT)
            .text_size(TEXT_SIZE)
            .line_height(LINE_HEIGHT)
            .text_color(theme.text)
            .flex()
            .items_center()
            .child(symbol)
    });
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(
            div()
                .relative()
                .w_full()
                .max_w(COLUMN_WIDTH)
                .children(layers)
                .children(marker)
                .child(
                    div()
                        .relative()
                        .pl(rems(left))
                        .pr(rems(right))
                        .pt(rems(padding_top + top))
                        .pb(rems(padding_bottom + bottom))
                        .child(content),
                ),
        )
        .into_any_element()
}

/// Space above and below a block, tighter between list items.
const PADDING: f32 = 0.3125;
const ITEM_PADDING: f32 = 0.125;
