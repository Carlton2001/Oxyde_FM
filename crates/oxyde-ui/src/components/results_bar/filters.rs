//! The fields and buttons of the bar, then the folders left out.
use super::ResultsBar;
use crate::app::OxydeApp;
use crate::components::file_list::filter_summary;
use crate::components::file_list::headers::{filter_anchor, open_filter};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, button::menu_chevron, separator};
use crate::format::date_format;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::{OxydeTheme, ThemeContext};
use crate::workspace::FilterColumn;
use gpui::prelude::*;
use gpui::*;

/// A labelled button of the bar, lit while what it opens narrows the results.
fn bar_control(
    id: SharedString,
    label: SharedString,
    active: bool,
    chevron: Option<bool>,
    theme: OxydeTheme,
) -> Stateful<Div> {
    let color = if active { theme.accent } else { theme.text };
    let cell = bar_button::cell(id, crate::style::NAV_BAR_HEIGHT);
    bar_button::labelled(bar_button::fill(cell, true, active, theme), rems(0.375))
        .relative()
        .text_color(color)
        .child(label)
        .children(chevron.map(|up| menu_chevron(up, color)))
}

pub(super) fn render(bar: &ResultsBar, cx: &App) -> impl IntoElement {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let flags = bar.tab.column_filter_flags();
    let format = date_format(cx);
    let filter = |column: FilterColumn, message: Message, part: &str, active: bool| {
        let key = bar.id(part).to_string();
        let (handle, pane, owner) = (bar.handle.clone(), bar.pane_id.to_owned(), key.clone());
        let summary = active
            .then(|| filter_summary(bar.tab, column, i18n, format))
            .flatten();
        bar_control(
            key.clone().into(),
            i18n.text(message),
            active,
            Some(false),
            theme,
        )
        .child(filter_anchor(key, bar.handle.clone()))
        .when_some(summary, |button, summary| {
            button.fixed_tooltip(Tooltip::text(summary))
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            open_filter(&handle, &pane, column, &owner, event.position, window, cx)
        })
    };
    let folders = {
        let (handle, tab_id) = (bar.handle.clone(), bar.tab.id.clone());
        let open = bar.tree.is_open();
        bar_control(
            bar.id("folders"),
            i18n.text(Message::ResultsFolders),
            open || !bar.tree.ignored().is_empty(),
            Some(open),
            theme,
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            handle.update(cx, |this, cx| this.toggle_result_folders(&tab_id, cx))
        })
    };
    let clear = bar.tab.is_filtered().then(|| {
        let (handle, pane) = (bar.handle.clone(), bar.pane_id.to_owned());
        bar_control(
            bar.id("clear"),
            i18n.text(Message::FilterClearAll),
            false,
            None,
            theme,
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            handle.update(cx, |this, cx| this.clear_filters(&pane, cx))
        })
    });
    let part = || div().h(crate::style::NAV_BAR_HEIGHT).flex().items_center();
    // In a narrow pane, the buttons go under the field.
    bar.takes_keyboard(div())
        .flex_none()
        .flex()
        .flex_wrap()
        .bg(theme.surface)
        .text_size(rems(0.8125))
        .child(
            part()
                .flex_1()
                .min_w(rems(12.0))
                .child(
                    svg()
                        .path("icons/search.svg")
                        .size(rems(1.0))
                        .ml(rems(1.0))
                        .flex_none()
                        .text_color(theme.text_muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(crate::components::input::BAR_FIELD_HEIGHT)
                        .children(bar.tab.results_field().cloned()),
                ),
        )
        .child(
            part()
                .flex_none()
                .children(clear)
                .child(separator::vertical(theme.border))
                .child(filter(
                    FilterColumn::Size,
                    Message::ColumnSize,
                    "filter-size",
                    flags.sizes,
                ))
                .child(filter(
                    FilterColumn::Type,
                    Message::ColumnType,
                    "filter-type",
                    flags.types,
                ))
                .child(folders),
        )
}

/// The folders left out, each to be taken back by a click. The tree shows them itself, and
/// another row over it would move its folders under the pointer.
pub(super) fn ignored(bar: &ResultsBar, cx: &App) -> Option<impl IntoElement> {
    let ignored = bar.tree.ignored();
    if ignored.is_empty() || bar.tree.is_open() {
        return None;
    }
    let theme = *cx.theme();
    let hint = cx.i18n().text(if bar.tab.is_duplicates() {
        Message::DuplicateIgnoredHint
    } else {
        Message::ResultsIgnoredHint
    });
    let chips = ignored.iter().map(|folder| {
        let shown = oxyde_core::utils::path_text::display(folder);
        let mut args = FluentArgs::new();
        args.set("folder", shown.clone());
        let (handle, tab_id, folder) = (bar.handle.clone(), bar.tab.id.clone(), folder.clone());
        div()
            .id(SharedString::from(format!(
                "results-ignored-{}-{folder}",
                bar.pane_id
            )))
            .max_w_full()
            .h(rems(1.5))
            .pl(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.25))
            .rounded(rems(0.3125))
            .bg(theme.selected)
            .text_color(theme.accent)
            .group("results-ignored")
            .fixed_tooltip(Tooltip::text(format!("{shown}\n{hint}")))
            .on_click(move |_, _, cx| {
                handle.update(cx, |this: &mut OxydeApp, cx| {
                    this.toggle_ignored_folder(&tab_id, &folder, cx)
                })
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(cx.i18n().text_with_args(Message::ResultsIgnored, &args)),
            )
            .child(
                div()
                    .size(rems(1.5))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(rems(0.3125))
                    .group_hover("results-ignored", move |style| {
                        style.bg(theme.control_hover)
                    })
                    .child(
                        svg()
                            .path("icons/x.svg")
                            .size(rems(0.875))
                            .text_color(theme.accent),
                    ),
            )
    });
    Some(
        bar.takes_keyboard(div())
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(rems(0.375))
            .px(rems(1.0))
            .py(rems(0.375))
            .bg(theme.surface)
            .text_size(rems(0.75))
            .children(chips),
    )
}
