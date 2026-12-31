//! The gallery of a tab, laid out once for what it shows, and the place of an entry in any
//! of the views, for scrolling.
use crate::date_groups::{display_rows, row_height, DisplayRow};
use crate::gallery::{measuring::Measuring, Frame, Gallery};
use crate::workspace::{TabState, ViewMode};
use gpui::{point, px, ScrollStrategy};
use std::cell::RefCell;
use std::sync::Arc;

#[cfg(test)]
#[path = "tests/gallery.rs"]
mod tests;

#[derive(Clone, Default)]
pub(crate) struct GalleryState {
    layout: RefCell<Option<Arc<Gallery>>>,
    pub(crate) measuring: Measuring,
}

impl TabState {
    pub(crate) fn shows_gallery(&self) -> bool {
        self.gallery && self.view_mode == ViewMode::Grid
    }

    /// The layout of the gallery in a pane `width` wide, or as wide as it was last drawn.
    /// None in the other views, and without a width before the first drawing.
    ///
    /// A new layout of the same entries, resized or with proportions learned meanwhile,
    /// keeps the first card in view where it is.
    pub(crate) fn gallery_layout(&self, width: Option<f32>) -> Option<Arc<Gallery>> {
        if !self.shows_gallery() {
            return None;
        }
        let mut cache = self.gallery_state.layout.borrow_mut();
        let width = width.or_else(|| Some(cache.as_ref()?.frame.width))?;
        let frame = Frame::current(width);
        let rows = self.presentation(None, 1).rows.clone();
        let previous = cache
            .take()
            .filter(|previous| Arc::ptr_eq(&previous.rows, &rows));
        let gallery = match previous {
            Some(previous) if previous.frame == frame => previous,
            previous => {
                let gallery = Arc::new(Gallery::of_files(rows, self.filtered_files(), frame));
                if let Some(previous) = previous {
                    self.keep_in_view(&previous, &gallery);
                }
                gallery
            }
        };
        *cache = Some(gallery.clone());
        Some(gallery)
    }

    fn keep_in_view(&self, previous: &Gallery, gallery: &Gallery) {
        let scroll = &self.list_scroll.0.borrow().base_handle;
        let offset = -scroll.offset().y.as_f32();
        if offset <= 0.0 {
            return;
        }
        let mut in_view = previous.between(offset, f32::INFINITY);
        let first = in_view.next();
        // One cut by the top edge says less of what the user looks at.
        let whole = in_view
            .take_while(|place| place.top < offset + scroll.bounds().size.height.as_f32())
            .find(|place| place.top >= offset);
        let Some(anchor) = first
            .filter(|first| first.top >= offset)
            .or(whole)
            .or(first)
        else {
            return;
        };
        if let Some(place) = gallery.place(anchor.index) {
            let offset = (place.top + offset - anchor.top).max(0.0);
            scroll.set_offset(point(scroll.offset().x, px(-offset)));
        }
    }

    /// The top and the height of what holds an entry: its card in the gallery, elsewhere its
    /// row among `rows`. None in a folded group.
    pub(crate) fn extent(&self, rows: &[DisplayRow], index: usize) -> Option<(f32, f32)> {
        if self.shows_gallery() {
            let gallery = self.gallery_layout(None)?;
            return gallery.place(index).map(|place| (place.top, place.height));
        }
        let cards = self.view_mode.cards();
        let mut top = 0.0;
        for row in rows {
            let height = row_height(row, cards);
            if matches!(row, DisplayRow::Files(indices) if indices.contains(&index)) {
                return Some((top, height));
            }
            top += height;
        }
        None
    }

    /// Scrolls to put an entry at the top of a pane `width` wide.
    pub(crate) fn show_at_top(&self, index: usize, width: f32) {
        // Laid out for this width before anything asks for places in it.
        self.gallery_layout(Some(width));
        let rows = display_rows(
            self.filtered_files(),
            self.grouping(),
            &self.collapsed_groups,
            self.card_columns(width),
        );
        if self.view_mode.cards().is_some() {
            if let Some((top, _)) = self.extent(&rows, index) {
                let scroll = &self.list_scroll.0.borrow().base_handle;
                scroll.set_offset(point(px(0.0), px(-top)));
            }
        } else if let Some(row) = rows
            .iter()
            .position(|row| matches!(row, DisplayRow::Files(indices) if indices.contains(&index)))
        {
            self.list_scroll.scroll_to_item(row, ScrollStrategy::Top);
        }
    }
}
