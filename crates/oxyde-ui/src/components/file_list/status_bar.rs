//! The bar under a list, in its three views: what the list holds on the left, its buttons on
//! the right. A narrow pane shortens the first and never cuts the second.
use super::filter_status;
use super::presentation::status_actions;
use crate::app::OxydeApp;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::format::{format_number, format_size};
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use crate::workspace::{SelectionSnapshot, TabState};
use gpui::prelude::*;
use gpui::*;

/// « 3 folders », « 12 files »
fn count(count: usize, message: Message, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("count", count);
    args.set("number", format_number(count as u64, i18n.language()));
    i18n.text_with_args(message, &args)
}

/// What is selected among the entries shown, `None` without any.
fn selected(selection: &SelectionSnapshot, i18n: &I18n) -> Option<SharedString> {
    let (folders, files) = (selection.folders, selection.file_count);
    if selection.shown.is_empty() {
        return None;
    }
    let number = |count: usize| format_number(count as u64, i18n.language());
    let mut args = FluentArgs::new();
    args.set("count", selection.shown.len());
    args.set("number", number(selection.shown.len()));
    args.set("folder_count", folders);
    args.set("file_count", files);
    args.set("folders", number(folders));
    args.set("files", number(files));
    args.set(
        "size",
        format_size(selection.bytes, false, false, i18n.language()),
    );
    let message = match (folders, files) {
        (0, _) => Message::SelectedFiles,
        (_, 0) => Message::SelectedFolders,
        _ => Message::SelectedMixed,
    };
    Some(i18n.text_with_args(message, &args))
}

/// The bar of the list of `pane_id`, which shows `folders` and `files`.
pub(super) fn render(
    view: &OxydeApp,
    tab: &TabState,
    pane_id: &str,
    (folders, files): (usize, usize),
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let theme: OxydeTheme = *cx.theme();
    let corner = view.pane_corner(pane_id);
    let worded = view.words_bars(pane_id);
    // Short of room, « 0 folders » goes when there are files, and the other way round.
    let (tell_folders, tell_files) = (worded || folders > 0 || files == 0, worded || files > 0);
    let folders = count(folders, Message::StatusFolders, cx.i18n());
    let files = count(files, Message::StatusFiles, cx.i18n());
    // The duplicates tell what their filters hide above their groups.
    let hidden = (!tab.is_duplicates())
        .then(|| {
            let hidden = tab.files.len().saturating_sub(tab.filtered_files().len());
            filter_status::hidden_button(tab, pane_id, hidden, worded, handle.clone(), theme, cx)
        })
        .flatten();
    let selected = selected(&tab.selection_snapshot(), cx.i18n());
    let counts = div()
        .id(SharedString::from(format!("status-counts-{pane_id}")))
        .min_w_0()
        .overflow_hidden()
        .flex()
        .gap_3()
        .when(!worded, |counts| {
            counts.fixed_tooltip(Tooltip::text(format!("{folders}\n{files}")))
        })
        .when(tell_folders, |counts| {
            counts.child(div().flex_none().child(folders))
        })
        .when(tell_files, |counts| {
            counts.child(div().min_w_0().truncate().child(files))
        });
    // The first to give way.
    let selected = selected.map(|selected| {
        div()
            .flex_shrink(100.0)
            .min_w_0()
            .overflow_hidden()
            .flex()
            .gap_3()
            .child("•")
            .child(
                div()
                    .id(SharedString::from(format!(
                        "file-selection-summary-{pane_id}"
                    )))
                    .min_w_0()
                    .truncate()
                    .text_color(theme.accent)
                    .fixed_tooltip(Tooltip::text(selected.clone()))
                    .child(selected),
            )
    });
    div()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(super::status_bar_height()))
        .flex()
        .items_center()
        .bg(theme.header)
        .rounded_br(corner)
        .border_t(rems(0.0625))
        .border_color(theme.border)
        .text_size(rems(0.75))
        .text_color(theme.text)
        .tabular_figures()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap_3()
                .pl_3()
                .child(counts)
                .children(hidden)
                .children(selected),
        )
        .child(status_actions(
            pane_id,
            tab.measures_folders().then_some(tab.show_size_histogram),
            (!tab.is_duplicates()).then(|| tab.is_grouped()),
            tab.view_mode,
            tab.gallery,
            corner,
            handle,
            theme,
            cx,
        ))
}

#[cfg(test)]
#[path = "tests/status_bar.rs"]
mod tests;
