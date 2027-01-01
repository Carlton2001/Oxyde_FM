//! What the filters hide: a button of the bar that counts the entries, and a way out of a
//! list they empty.
use crate::app::OxydeApp;
use crate::components::dialog::button;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, button::ButtonVariant};
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::OxydeTheme;
use crate::workspace::{TabLoadStatus, TabState};
use gpui::prelude::*;
use gpui::*;

/// « 12 hidden », lit as the toggles beside it while a filter is set: a press clears them all,
/// and the tooltip lists them. A bar short of room leaves out the word.
pub(crate) fn hidden_button(
    tab: &TabState,
    pane_id: &str,
    hidden: usize,
    worded: bool,
    handle: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &App,
) -> Option<impl IntoElement> {
    if !tab.is_filtered() {
        return None;
    }
    let i18n = cx.i18n();
    let number = crate::format::format_number(hidden as u64, i18n.language());
    let mut args = FluentArgs::new();
    args.set("count", hidden);
    args.set("number", number.clone());
    let words = i18n.text_with_args(Message::FilterHidden, &args);
    let mut tooltip = super::filters::filters_summary(tab, i18n, crate::format::date_format(cx));
    if !worded {
        tooltip = format!("{words}\n{tooltip}");
    }
    let pane_id = pane_id.to_string();
    let cell = bar_button::cell(
        SharedString::from(format!("filter-hidden-{pane_id}")),
        crate::style::STATUS_BAR_HEIGHT,
    );
    Some(
        bar_button::fill(bar_button::labelled(cell, rems(0.375)), true, true, theme)
            .text_color(theme.accent)
            .fixed_tooltip(Tooltip::text(format!(
                "{tooltip}\n{}",
                i18n.text(Message::FilterClearAll)
            )))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                handle.update(cx, |this, cx| this.clear_filters(&pane_id, cx))
            })
            .child(bar_button::icon("icons/funnel.svg", theme.accent))
            .child(if worded { words } else { number.into() })
            .child(bar_button::icon("icons/x.svg", theme.accent)),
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
    // An error wraps in a narrow pane instead of leaving it on both sides.
    let text = div()
        .min_w_0()
        .px(rems(1.0))
        .text_align(TextAlign::Center)
        .child(message);
    if tab.files.is_empty() || !tab.filtered_files().is_empty() || !tab.is_filtered() {
        return text.into_any_element();
    }
    let pane_id = pane_id.to_string();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(rems(0.75))
        .child(text)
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
