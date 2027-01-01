use crate::date_groups::{display_rows, DisplayRow};
use crate::scale::rem_pixels;
use crate::workspace::TabState;
use gpui::*;

#[cfg(test)]
#[path = "scroll/tests/drawn_rows.rs"]
mod drawn_rows_tests;

#[cfg(test)]
#[path = "scroll/tests/resize.rs"]
mod resize_tests;

/// What a list shows at its top, whatever the size of its rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// So many rows down the details list, the last one in part.
    Row(f32),
    /// The line of cards that holds this entry.
    Entry(usize),
}

impl TabState {
    /// A length of the details list as it is drawn: the layout snaps it to device pixels.
    fn drawn(&self, length: f32) -> f32 {
        match self.drawn_scale.get() {
            scale if scale > 0.0 => crate::scale::device_snapped(length, scale),
            _ => length,
        }
    }

    /// The height of each row of the details list, which places row `i` at `i` times it.
    pub(crate) fn details_row_height(&self) -> f32 {
        self.drawn(crate::style::row_height())
    }

    pub(crate) fn details_header_height(&self) -> f32 {
        self.drawn(crate::style::column_header_height())
    }

    /// The height `row` takes in the view of this tab.
    pub(crate) fn drawn_row_height(&self, row: &DisplayRow) -> f32 {
        match self.view_mode.cards() {
            None => self.details_row_height(),
            cards => crate::date_groups::row_height(row, cards),
        }
    }

    /// What the list shows at its top in a pane `width` wide, to show it again once the rows
    /// or the cards have another size. None at the very top, which stays there, and in the
    /// gallery, which keeps its place by itself.
    pub(crate) fn place_shown(&self, width: f32) -> Option<Place> {
        let offset = -self.list_scroll.0.borrow().base_handle.offset().y.as_f32();
        if offset <= 0.0 || self.shows_gallery() {
            return None;
        }
        if self.view_mode.cards().is_none() {
            return Some(Place::Row(offset / self.details_row_height()));
        }
        let mut bottom = 0.0;
        self.rows_shown(width).iter().find_map(|row| {
            bottom += self.drawn_row_height(row);
            match row {
                DisplayRow::Files(indices) if bottom > offset => {
                    indices.first().copied().map(Place::Entry)
                }
                _ => None,
            }
        })
    }

    /// Shows `place` at the top in a pane `width` wide.
    pub(crate) fn show_place(&self, place: Place, width: f32) {
        match place {
            Place::Row(row) => {
                let scroll = &self.list_scroll.0.borrow().base_handle;
                let offset = row * self.details_row_height();
                scroll.set_offset(point(scroll.offset().x, px(-offset)));
            }
            Place::Entry(index) => self.show_at_top(index, width),
        }
    }

    /// Whether the cursor's entry shows, at least in part, in a pane `width` wide.
    pub(crate) fn cursor_in_view(&self, width: f32) -> bool {
        let Some((top, height)) = self.cursor_extent(width) else {
            return false;
        };
        let scroll = &self.list_scroll.0.borrow().base_handle;
        let offset = -scroll.offset().y.as_f32();
        top + height > offset && top < offset + scroll.bounds().size.height.as_f32()
    }

    fn rows_shown(&self, width: f32) -> Vec<DisplayRow> {
        display_rows(
            self.filtered_files(),
            self.grouping(),
            &self.collapsed_groups,
            self.card_columns(width),
        )
    }

    /// The top and the height of what holds the cursor's entry.
    fn cursor_extent(&self, width: f32) -> Option<(f32, f32)> {
        let path = self
            .keyboard_cursor
            .as_ref()
            .or(self.selection_anchor.as_ref())?;
        let index = self
            .filtered_files()
            .iter()
            .position(|file| &file.path == path)?;
        self.gallery_layout(Some(width));
        self.extent(&self.rows_shown(width), index)
    }

    pub(crate) fn keep_cursor_visible(&self, pane_size: Size<f32>) {
        let Some((top, height)) = self.cursor_extent(pane_size.width) else {
            return;
        };
        let grid = self.view_mode.cards().is_some();
        let viewport = (pane_size.height
            - rem_pixels(crate::style::TAB_BAR_HEIGHT).as_f32()
            - rem_pixels(crate::style::NAV_BAR_HEIGHT).as_f32()
            - rem_pixels(rems(2.0)).as_f32()
            - self
                .results()
                .map_or(0.0, |results| results.bar_height.get())
            - if grid {
                0.0
            } else {
                crate::style::column_header_height() + crate::components::scrollbar::track_width()
            })
        .max(1.0);
        let scroll = &self.list_scroll.0.borrow().base_handle;
        let visible_top = -scroll.offset().y.as_f32();
        let target = if top < visible_top {
            top
        } else if top + height > visible_top + viewport {
            (top + height - viewport).max(0.0)
        } else {
            visible_top
        };
        scroll.set_offset(point(scroll.offset().x, px(-target)));
    }
}
