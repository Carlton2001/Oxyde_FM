//! Sorting and the column filters. The filter panel's state and its opening live in `panel`,
//! its drawing in `context_menu_render::column_filter`; the grid view's submenus in `grid_menu`.
use crate::app::OxydeApp;
use crate::workspace::{DateRange, FilterColumn, FilterValue, SizeRange, TabState};
use gpui::*;

mod grid_menu;
mod panel;
pub(crate) use grid_menu::{GridMenu, GridMenuKind};
pub(crate) use panel::{ColumnFilterPanel, RangeEditor, TYPE_SEARCH_THRESHOLD};

impl OxydeApp {
    pub fn toggle_sort(
        &mut self,
        pane_id: &str,
        column: crate::workspace::SortColumn,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            if tab.sort_column == column {
                tab.sort_direction = match tab.sort_direction {
                    crate::workspace::SortDirection::Ascending => {
                        crate::workspace::SortDirection::Descending
                    }
                    crate::workspace::SortDirection::Descending => {
                        crate::workspace::SortDirection::Ascending
                    }
                };
            } else {
                tab.sort_column = column;
                tab.sort_direction = crate::workspace::SortDirection::Ascending;
            }
            let id = tab.id.clone();
            self.prepare_current_tab(id, cx);
            self.save_workspace(cx);
            cx.notify();
        }
    }

    /// Applies `change` to the filters of the active tab of `pane_id`, then filters it again
    /// off the UI thread.
    fn change_filters(
        &mut self,
        pane_id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TabState),
    ) {
        let Some(pane) = self.state.find_pane_mut(pane_id) else {
            return;
        };
        let tab = pane.active_tab_mut();
        change(tab);
        let id = tab.id.clone();
        if tab.is_duplicates() {
            // They keep or hide whole groups: the copies listed stay.
            self.refresh_duplicate_groups(&id, cx);
        } else {
            self.prepare_current_tab(id, cx);
        }
        self.refresh_grid_menus(cx);
    }

    pub(crate) fn toggle_filter_value(
        &mut self,
        pane_id: &str,
        value: FilterValue,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| {
            let checked = tab.is_value_checked(&value);
            tab.set_value_checked(value, !checked);
        });
        self.empty_range_fields(cx);
    }

    /// Checks every value of `values`, or unchecks them when `checked` is false.
    pub(crate) fn set_filter_values(
        &mut self,
        pane_id: &str,
        values: Vec<FilterValue>,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| {
            for value in values {
                tab.set_value_checked(value, checked);
            }
        });
        self.empty_range_fields(cx);
    }

    pub(crate) fn set_name_filter(&mut self, pane_id: &str, text: String, cx: &mut Context<Self>) {
        self.change_filters(pane_id, cx, |tab| tab.filter_name = text);
    }

    pub(crate) fn toggle_name_regex(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.change_filters(pane_id, cx, |tab| {
            tab.filter_name_regex = !tab.filter_name_regex
        });
    }

    pub(crate) fn set_location_filter(
        &mut self,
        pane_id: &str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| tab.filter_original_location = text);
    }

    pub(crate) fn set_size_range(
        &mut self,
        pane_id: &str,
        range: SizeRange,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| tab.set_size_range(range));
    }

    pub(crate) fn set_date_range(
        &mut self,
        pane_id: &str,
        column: FilterColumn,
        range: DateRange,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| tab.set_date_range(column, range));
    }

    pub(crate) fn toggle_keep_filters(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            tab.keep_filters = !tab.keep_filters;
            cx.notify();
        }
    }

    /// Removes the filter of `column`, and empties the open panel's fields with it.
    pub(crate) fn clear_column_filter(
        &mut self,
        pane_id: &str,
        column: FilterColumn,
        cx: &mut Context<Self>,
    ) {
        self.change_filters(pane_id, cx, |tab| tab.clear_column_filter(column));
        self.reset_filter_panel(cx);
    }

    /// Shows every entry of the active tab of `pane_id` again: its column filters, the text
    /// and the folders of its filter bar and the text searched in the trash go.
    pub(crate) fn clear_filters(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.state.find_pane(pane_id).map(|pane| pane.active_tab()) else {
            return;
        };
        let id = tab.id.clone();
        if tab.is_duplicates() {
            self.clear_duplicate_filters(&id, cx);
            return;
        }
        if tab.filters_in_place() {
            self.clear_quick_search(&id, cx);
        }
        self.clear_results_text(&id, cx);
        self.change_filters(pane_id, cx, |tab| {
            tab.clear_column_filters();
            if let Some(results) = tab.results_mut() {
                results.tree.take_all_back();
            }
        });
        self.reset_filter_panel(cx);
    }
}
