//! The gallery's content: its headers and the cards in view, each at the place its layout
//! gives it.
use super::cells::{Cells, Slot};
use crate::date_groups::DisplayRow;
use crate::gallery::Gallery;
use crate::scale::logical;
use gpui::prelude::*;
use gpui::*;

/// How far past the edges cards are made: their thumbnails load before they come in view.
const OVERSCAN: f32 = 320.0;

pub(super) fn render(
    gallery: &Gallery,
    cells: &Cells<'_>,
    offset: f32,
    viewport: f32,
    cx: &mut App,
) -> Div {
    let (top, bottom) = (
        offset - logical(OVERSCAN),
        offset + viewport + logical(OVERSCAN),
    );
    let mut children = Vec::new();
    for (row, header_top) in &gallery.headers {
        let height = crate::style::row_height();
        if header_top + height < top || *header_top > bottom {
            continue;
        }
        if let DisplayRow::Header(group, count) = &gallery.rows[*row] {
            children.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(*header_top))
                    .child(cells.header(group, *count, cx))
                    .into_any_element(),
            );
        }
    }
    for place in gallery.between(top, bottom) {
        let slot = Slot {
            width: gallery.column_width,
            height: place.height,
            picture: place.picture,
        };
        children.push(
            div()
                .absolute()
                .left(px(gallery.left(place)))
                .top(px(place.top))
                .child(cells.card(place.index, slot, cx))
                .into_any_element(),
        );
    }
    div()
        .relative()
        .w_full()
        .flex_none()
        .h(px(gallery.height))
        .children(children)
}
