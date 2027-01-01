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

    pub(crate) fn keep_cursor_visible(&mut self, pane_size: Size<f32>) {
        let Some(path) = self
            .keyboard_cursor
            .as_ref()
            .or(self.selection_anchor.as_ref())
        else {
            return;
        };
        let Some(index) = self
            .filtered_files()
            .iter()
            .position(|file| &file.path == path)
        else {
            return;
        };
        let grid = self.view_mode.cards().is_some();
        self.gallery_layout(Some(pane_size.width));
        let rows = display_rows(
            self.filtered_files(),
            self.grouping(),
            &self.collapsed_groups,
            self.card_columns(pane_size.width),
        );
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
        if let Some((top, height)) = self.extent(&rows, index) {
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
}
