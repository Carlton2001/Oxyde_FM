//! The strip over the table: what its rows are, how many of them the filters leave, and the
//! button that clears these.
use super::Shell;
use crate::components::file_list::hidden_button;
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// « 131 of 2,009 groups of duplicates », without the total when all are shown, then
/// « 566 files ».
fn counts(shown: usize, total: usize, files: usize, i18n: &I18n) -> [SharedString; 2] {
    let number = |count: usize| format_number(count as u64, i18n.language());
    let mut args = FluentArgs::new();
    args.set("groups", total);
    args.set("group_count", number(total));
    args.set("shown", number(shown));
    args.set("file_count", files);
    args.set("file_number", number(files));
    let groups = if shown == total {
        Message::DuplicateGroups
    } else {
        Message::DuplicateGroupsShown
    };
    [groups, Message::DuplicateFiles].map(|message| i18n.text_with_args(message, &args))
}

pub(super) fn render(shell: &Shell, cx: &App) -> impl IntoElement {
    let theme = *cx.theme();
    let view = &shell.view.shown;
    let (shown, total) = (view.groups.len(), view.listing.groups.len());
    let [groups, files] = counts(shown, total, view.files, cx.i18n());
    let hidden = hidden_button(
        shell.tab,
        shell.pane_id,
        total.saturating_sub(shown),
        shell.app.words_bars(shell.pane_id),
        shell.handle.clone(),
        theme,
        cx,
    );
    shell
        .title("groups-title", groups, Some(files), &theme)
        // The button ends the strip, against its edge.
        .when_some(hidden, |strip, hidden| {
            strip.pr_0().child(div().flex_1()).child(hidden)
        })
}

#[cfg(test)]
#[path = "tests/groups_header.rs"]
mod tests;
