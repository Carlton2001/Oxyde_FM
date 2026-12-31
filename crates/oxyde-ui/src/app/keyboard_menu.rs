//! The Menu key and Shift+F10 open at the selection, where a right click on it would.
use super::selection::scroll_row_into_view;
use super::{ContextMenuContent, ContextMenuInstance, OxydeApp};
use crate::components::{oxyde_context_menu_items, pane_context_menu_items, with_grid_sort};
use crate::date_groups::{display_rows, row_height, DisplayRow};
use crate::i18n::I18nContext;
use crate::paths::paths_match;
use crate::scale::logical;
use crate::style::GridGeometry;
use gpui::*;

/// The top, height and column of the row holding a file.
fn file_place(
    rows: &[DisplayRow],
    index: usize,
    cards: Option<crate::style::CardLayout>,
) -> Option<(f32, f32, usize)> {
    let mut top = 0.0;
    for row in rows {
        let height = row_height(row, cards);
        if let DisplayRow::Files(indices) = row {
            if let Some(column) = indices.iter().position(|file| *file == index) {
                return Some((top, height, column));
            }
        }
        top += height;
    }
    None
}

impl OxydeApp {
    pub(super) fn open_keyboard_context_menu(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let pane_id = self.state.active_pane_id.clone();
        let width = self
            .list_bounds
            .get(&pane_id)
            .map_or(self.list_width, |bounds| bounds.size.width);
        let Some(pane) = self.state.find_pane(&pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        let cards = tab.view_mode.cards();
        let grid = cards.is_some();
        let gallery = tab.gallery_layout(Some(width));
        let geometry = cards.filter(|_| gallery.is_none()).map(|layout| {
            GridGeometry::for_viewport(layout, width, crate::components::scrollbar::track_width())
        });
        let rows = display_rows(
            tab.filtered_files(),
            tab.grouping(),
            &tab.collapsed_groups,
            geometry.as_ref().map_or(1, |geometry| geometry.columns),
        );
        // The entry the list outlines, which F2 renames too.
        let target = tab.action_target(&rows).and_then(|path| {
            tab.filtered_files()
                .iter()
                .position(|file| file.path == path)
        });
        let scroll = tab.list_scroll.0.borrow().base_handle.clone();
        let place = target.and_then(|index| match &gallery {
            Some(gallery) => gallery
                .place(index)
                .map(|place| (place.top, place.height, place.column)),
            None => file_place(&rows, index, cards),
        });
        if let Some(index) = target {
            scroll_row_into_view(tab, &rows, index);
        }
        let bounds = scroll.bounds();
        let inset = px(logical(32.0));
        let position = place.map_or(
            bounds.origin + point(inset, px(logical(8.0))),
            |(top, height, column)| {
                let cell = column as f32
                    * match (&gallery, &geometry) {
                        (Some(gallery), _) => gallery.column_width,
                        (None, Some(geometry)) => geometry.cell_width,
                        (None, None) => 0.0,
                    };
                let below = top + if grid { height / 2.0 } else { height };
                point(
                    bounds.left() + px(cell) + inset,
                    (bounds.top() + scroll.offset().y + px(below)).min(bounds.bottom()),
                )
            },
        );
        let file = target.map(|index| tab.filtered_files()[index].clone());
        let cloud_target = file
            .as_ref()
            .and_then(|file| file.cloud_status.map(|_| file.path.clone()));
        let shell_target = file.as_ref().map(|file| file.path.clone());
        self.note_clipboard(cx);
        let items = match file {
            Some(file) => {
                let pinned = self
                    .places
                    .pinned_items
                    .iter()
                    .any(|item| paths_match(&item.path, &file.path));
                oxyde_context_menu_items(
                    cx.i18n(),
                    handle.clone(),
                    file.is_dir,
                    pinned,
                    file.path,
                    self,
                )
            }
            None => pane_context_menu_items(cx.i18n(), handle.clone(), pane_id.clone(), self),
        };
        let items = with_grid_sort(items, self, handle, &pane_id, cx.i18n());
        self.context_menus.clear();
        self.context_menus.push(ContextMenuInstance {
            shortcuts: true,
            native_bounds: None,
            position,
            content: ContextMenuContent::Items(items),
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        if let Some(path) = cloud_target {
            self.resolve_cloud_availability_menu(&path, cx);
        }
        if let Some(path) = &shell_target {
            self.offer_run_as_program(path, cx);
        }
        match shell_target {
            Some(path) => {
                self.show_pinned_shell_entries(self.context_action_paths(&path), false, cx)
            }
            None => self.show_pinned_background_entries(&pane_id, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "keyboard_menu/tests/place.rs"]
mod place_tests;
