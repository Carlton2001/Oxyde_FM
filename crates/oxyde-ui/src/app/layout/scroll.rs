use crate::app::OxydeApp;
use crate::scale::logical;
use gpui::*;

impl OxydeApp {
    pub fn clamp_scrolls(&mut self) {
        // Clamp Sidebar horizontal scroll
        let sidebar_viewport_w = self.sidebar_display_width();
        let sidebar_content_w = self.sidebar_content_width;
        let sidebar_max_offset_x = (sidebar_content_w - sidebar_viewport_w).max(0.0);
        let offset = self.sidebar_scroll_h.offset();
        if let Some(x) = clamped(offset.x, sidebar_max_offset_x) {
            self.sidebar_scroll_h.set_offset(Point::new(x, offset.y));
        }

        // Clamp FileList horizontal scrolls for all panes
        let p_sizes = &self.pane_sizes;
        let l_w = self.list_width;
        let l_h = self.panes_height();
        let permissions = self.show_permissions_column();

        self.state.layout.visit_panes_mut(&mut |pane| {
            let pane_id = pane.id.clone();
            let active_tab = pane.active_tab_mut();
            let pane_size = p_sizes.get(&pane_id).cloned().unwrap_or(Size {
                width: l_w,
                height: l_h,
            });

            let columns = crate::style::DetailsColumnWidths::for_viewport_with_search(
                pane_size.width - logical(active_tab.fixed_columns_width(permissions)),
                active_tab.type_col_width,
                active_tab.size_col_width,
                active_tab.date_col_width,
                active_tab.quick_search.is_some() || active_tab.path == "trash://",
            );
            let total_w =
                columns.content_width() + logical(active_tab.fixed_columns_width(permissions));

            let max_h_offset = (total_w - pane_size.width).max(0.0);
            let offset = active_tab.list_scroll_h.offset();
            if let Some(x) = clamped(offset.x, max_h_offset) {
                active_tab.list_scroll_h.set_offset(Point::new(x, offset.y));
            }
            if let Some(groups) = active_tab.duplicate_groups() {
                let width = crate::components::duplicate_groups::content_width(
                    pane_size.width,
                    groups.widths,
                );
                let offset = groups.scroll_h.offset();
                if let Some(x) = clamped(offset.x, width - pane_size.width) {
                    groups.scroll_h.set_offset(Point::new(x, offset.y));
                }
            }
        });

        // Clamp Breadcrumb scroll
        if let Some((_, _, _, dirs)) = &self.breadcrumb_menu {
            let item_count = dirs.len();
            let content_h = item_count as f32 * crate::style::menu_item_height();
            let viewport_h = content_h.min(logical(360.0));
            let max_v_offset = (content_h - viewport_h).max(0.0);
            let handle = &self.breadcrumb_scroll.0.borrow().base_handle;
            if let Some(y) = clamped(handle.offset().y, max_v_offset) {
                handle.set_offset(Point::new(px(0.0), y));
            }
        } else {
            self.breadcrumb_scroll
                .0
                .borrow()
                .base_handle
                .set_offset(Point::new(px(0.0), px(0.0)));
        }

        // Clamp ContextMenu scrolls
        for instance in &self.context_menus {
            // A filter panel's list measures itself; GPUI clamps its offset.
            if matches!(
                instance.content,
                crate::app::ContextMenuContent::ColumnFilter(_)
            ) {
                continue;
            }
            let item_count = match &instance.content {
                crate::app::ContextMenuContent::NativeItems { items, .. } => items.len(),
                content => content.items().map_or(0, |items| {
                    items
                        .iter()
                        .filter(|item| {
                            !matches!(
                                item.icon,
                                Some(crate::components::dropdown::IconName::Separator)
                            )
                        })
                        .count()
                }),
            };
            let separators = instance.content.items().map_or(0, |items| {
                items
                    .iter()
                    .filter(|item| {
                        matches!(
                            item.icon,
                            Some(crate::components::dropdown::IconName::Separator)
                        )
                    })
                    .count()
            });
            if item_count > 0 {
                let content_h = item_count as f32 * crate::style::menu_item_height()
                    + separators as f32 * crate::style::menu_separator_height();
                let viewport_h = content_h.min(logical(480.0));
                let max_v_offset = (content_h - viewport_h).max(0.0);
                let handle = &instance.scroll_handle.0.borrow().base_handle;
                if let Some(y) = clamped(handle.offset().y, max_v_offset) {
                    handle.set_offset(Point::new(px(0.0), y));
                }
            } else {
                instance
                    .scroll_handle
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(Point::new(px(0.0), px(0.0)));
            }
        }
    }
}

/// The offset brought back within `-max..=0`, or `None` when it already is. A wheel at
/// the start leaves a positive offset until GPUI's prepaint clamps it: it goes back to
/// the start, not to the far end its absolute value would suggest.
fn clamped(offset: Pixels, max: f32) -> Option<Pixels> {
    let value = offset.as_f32();
    let within = value.clamp(-max.max(0.0), 0.0);
    (within != value).then(|| px(within))
}

#[cfg(test)]
#[path = "tests/scroll.rs"]
mod tests;
