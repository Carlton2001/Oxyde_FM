//! What the filters hide, in both views: a chip in the status bar and a way out of a list
//! they empty.
use crate::app::OxydeApp;
use crate::components::dialog::button;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::button::ButtonVariant;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::OxydeTheme;
use crate::workspace::{TabLoadStatus, TabState};
use gpui::prelude::*;
use gpui::*;

/// « 12 hidden », clearing the filters when clicked, while a filter is set, its tooltip listing them.
pub(super) fn chip(
    tab: &TabState,
    pane_id: &str,
    handle: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &App,
) -> Option<impl IntoElement> {
    // The duplicates say what their filters hide above their groups.
    if tab.is_duplicates() || !tab.is_filtered() {
        return None;
    }
    let hidden = tab.files.len().saturating_sub(tab.filtered_files().len());
    let mut args = FluentArgs::new();
    args.set("count", hidden);
    args.set(
        "number",
        crate::format::format_number(hidden as u64, cx.i18n().language()),
    );
    let summary = crate::components::file_list::filters_summary(
        tab,
        cx.i18n(),
        crate::format::date_format(cx),
    );
    let pane_id = pane_id.to_string();
    Some(
        div()
            .id(SharedString::from(format!("filter-chip-{pane_id}")))
            .flex_none()
            .h(rems(1.5))
            .pl(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.375))
            .rounded(rems(0.3125))
            .bg(theme.selected)
            .text_color(theme.accent)
            .group("filter-chip")
            // The whole chip clears the filters, its cross showing it under the pointer.
            .fixed_tooltip(Tooltip::text(format!(
                "{summary}
{}",
                cx.i18n().text(Message::FilterClearAll)
            )))
            .on_click(move |_, _, cx| {
                handle.update(cx, |this, cx| this.clear_filters(&pane_id, cx))
            })
            .child(
                svg()
                    .path("icons/funnel.svg")
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(theme.accent),
            )
            .child(cx.i18n().text_with_args(Message::FilterHidden, &args))
            .child(
                div()
                    .size(rems(1.5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(rems(0.3125))
                    .group_hover("filter-chip", move |style| style.bg(theme.control_hover))
                    .child(
                        svg()
                            .path("icons/x.svg")
                            .size(rems(0.875))
                            .text_color(theme.accent),
                    ),
            ),
    )
}

/// Why the list shows nothing, `None` when it shows entries.
pub(super) fn list_message(tab: &TabState, i18n: &I18n) -> Option<SharedString> {
    if !tab.filtered_files().is_empty() {
        return None;
    }
    if !tab.files.is_empty() {
        return Some(i18n.text(Message::EmptyFiltered));
    }
    Some(match &tab.load_status {
        TabLoadStatus::Loading if tab.is_duplicates() => tab.duplicates_progress(i18n),
        TabLoadStatus::Loading if tab.is_search() => i18n.text(Message::QuickSearchRunning),
        TabLoadStatus::Loading => i18n.text(Message::FolderLoading),
        TabLoadStatus::Ready => i18n.text(match &tab.quick_search {
            _ if tab.is_duplicates() => tab.no_duplicates_message(),
            Some(search) if search.stopped => Message::ResultsStopped,
            Some(_) => Message::QuickSearchEmpty,
            None => Message::FolderEmpty,
        }),
        TabLoadStatus::Error(message) => i18n.text(*message),
        TabLoadStatus::ArchiveLimit(failure) => {
            crate::format::error_detail(&failure.to_string(), i18n).into()
        }
        TabLoadStatus::ArchiveListing(failure) => {
            crate::format::error_detail(&failure.to_string(), i18n).into()
        }
    })
}

/// The empty list's message, with « Clear filters » when the filters emptied it.
pub(super) fn empty_message(
    message: SharedString,
    tab: &TabState,
    pane_id: &str,
    handle: Entity<OxydeApp>,
    cx: &App,
) -> AnyElement {
    if tab.files.is_empty() || !tab.filtered_files().is_empty() || !tab.is_filtered() {
        return div().child(message).into_any_element();
    }
    let pane_id = pane_id.to_string();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(rems(0.75))
        .child(message)
        .child(
            button(
                SharedString::from(format!("filter-empty-clear-{pane_id}")),
                cx.i18n().text(Message::FilterClearAll),
                ButtonVariant::Secondary,
            )
            .on_press(move |_, cx| handle.update(cx, |this, cx| this.clear_filters(&pane_id, cx))),
        )
        .into_any_element()
}
