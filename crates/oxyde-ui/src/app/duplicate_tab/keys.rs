//! The duplicates tab from the keyboard: its table is a region of its own, whose arrows go
//! from group to group, and its filter field is what Ctrl+F reaches.
use super::view::{GroupWidths, WidthsKey};
use super::{OxydeApp, TabState};
use crate::app::layout::measurements::{column_text_width, size_column_text, type_column_text};
use crate::format::{date_format, format_date, format_number};
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::style::metadata_column_width;
use gpui::*;

/// The size as wide as any other: every size shows at most four digits and a decimal.
const WIDEST_SIZE: u64 = 1023 * 1024 * 1024;
/// The most a type takes: a name may end in an extension of any length.
const WIDEST_TYPE: f32 = 100.0;

/// What the size column shows of a group: its files' size, or from the smallest to the
/// largest.
pub(crate) fn group_size_text((min, max): (u64, u64), i18n: &I18n) -> String {
    let size = |bytes| size_column_text(bytes, false, false, i18n);
    if min == max {
        return size(max);
    }
    let mut args = FluentArgs::new();
    args.set("min", size(min));
    args.set("max", size(max));
    i18n.text_with_args(Message::DuplicateSizeRange, &args)
        .to_string()
}

/// What the type column shows of a group: « JPG », or « JPG, PNG » when its files differ.
pub(crate) fn group_types_text(types: &[String], i18n: &I18n) -> String {
    let types: Vec<_> = types
        .iter()
        .map(|label| type_column_text(label, i18n))
        .collect();
    types.join(", ")
}

impl OxydeApp {
    /// Before each frame, for the duplicates tabs shown: their filter field, the widths of
    /// their columns, and the keyboard, which only a table shown may keep.
    pub(in crate::app) fn prepare_duplicate_tabs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut tabs = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            let tab = pane.active_tab();
            if tab.duplicate_groups().is_some() {
                tabs.push((tab.id.clone(), tab.search_input.is_none()));
            }
        });
        for (id, fieldless) in &tabs {
            if *fieldless {
                self.add_duplicate_filter_field(id, window, cx);
            }
            self.measure_duplicate_groups(id, window, cx);
        }
        let shown = self
            .state
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|pane| pane.active_tab().duplicate_groups().is_some());
        if !shown {
            if self.regions.groups.is_focused(window) {
                window.focus(&self.focus_handle, cx);
            }
        } else if std::mem::take(&mut self.regions.groups_wanted)
            && self.focus_handle.is_focused(window)
        {
            window.focus(&self.regions.groups, cx);
        }
    }

    /// Its Enter and Escape go to the groups.
    fn add_duplicate_filter_field(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.tab_mut(tab_id).map(|tab| tab.search_text.clone()) else {
            return;
        };
        let (id, groups) = (tab_id.to_owned(), self.regions.groups.clone());
        let input = self.new_results_field(text, groups, window, cx, move |this, text, cx| {
            this.change_search_text(&id, text, cx)
        });
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.search_input = input;
        }
    }

    fn measure_duplicate_groups(&mut self, tab_id: &str, window: &Window, cx: &mut Context<Self>) {
        let reference = crate::scale::normalized_reference(self.config.ui_rem_size);
        let format = date_format(cx);
        let i18n = cx.i18n();
        let Some(view) = self
            .tab_mut(tab_id)
            .and_then(TabState::duplicate_groups_mut)
        else {
            return;
        };
        let listing = &view.shown.listing;
        let key: WidthsKey = (
            reference,
            i18n.language(),
            format,
            listing.most_copies,
            listing.several_sizes,
            listing.types.clone(),
        );
        if view.widths_key.as_ref() == Some(&key) {
            return;
        }
        let measure = |text: &str, tabular: bool| column_text_width(window, cx, text, tabular);
        let column = |widest: f32, header, filtered| {
            let header = measure(i18n.text(header).as_ref(), false);
            metadata_column_width(widest, header, filtered)
        };
        let sizes = if listing.several_sizes {
            (WIDEST_SIZE, WIDEST_SIZE + 1)
        } else {
            (WIDEST_SIZE, WIDEST_SIZE)
        };
        view.widths = GroupWidths {
            copies: column(
                measure(
                    &format_number(listing.most_copies as u64, i18n.language()),
                    true,
                ),
                Message::DuplicateColumnCopies,
                false,
            ),
            // Wide enough for one type: a group seldom has two, and its tooltip tells them.
            file_type: column(
                listing
                    .types
                    .iter()
                    .map(|label| measure(&type_column_text(label, i18n), false))
                    .fold(0.0_f32, f32::max)
                    .min(WIDEST_TYPE),
                Message::ColumnType,
                true,
            ),
            size: column(
                measure(&group_size_text(sizes, i18n), true),
                Message::ColumnSize,
                true,
            ),
            modified: column(
                measure(&format_date(1_760_000_000_000, format), true),
                Message::ColumnModified,
                true,
            ),
        };
        view.widths_key = Some(key);
    }

    /// A key on the table of `pane_id`; true when it took it.
    pub(in crate::app) fn duplicate_groups_key(
        &mut self,
        pane_id: &str,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        if keystroke.key == "enter" {
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return true;
        }
        let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .map(|pane| pane.active_tab_mut())
        else {
            return false;
        };
        let id = tab.id.clone();
        let moved = tab
            .duplicate_groups_mut()
            .is_some_and(|view| view.step(&keystroke.key));
        if moved {
            self.open_duplicate_group(&id, cx);
        }
        moved
    }
}
