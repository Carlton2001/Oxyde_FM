//! The text and the button of the bar, then the folders left out.
use super::ResultsBar;
use crate::app::OxydeApp;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, button::menu_chevron};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

pub(super) fn render(bar: &ResultsBar, cx: &App) -> impl IntoElement {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let folders = {
        let (handle, tab_id) = (bar.handle.clone(), bar.tab.id.clone());
        let open = bar.tree.is_open();
        // Lit while it shows the tree, or while folders are left out.
        let active = open || !bar.tree.ignored().is_empty();
        let color = bar_button::icon_color(true, active, theme);
        let cell = bar_button::cell(bar.id("folders"), crate::style::NAV_BAR_HEIGHT);
        bar_button::labelled(bar_button::fill(cell, true, active, theme), rems(0.375))
            .text_color(color)
            .child(i18n.text(Message::ResultsFolders))
            .child(menu_chevron(open, color))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                handle.update(cx, |this, cx| this.toggle_result_folders(&tab_id, cx))
            })
    };
    let part = || div().h(crate::style::NAV_BAR_HEIGHT).flex().items_center();
    // In a narrow pane, the button goes under the field.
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
        .child(part().flex_none().child(folders))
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
