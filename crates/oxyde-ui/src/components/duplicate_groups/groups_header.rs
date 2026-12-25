//! The strip over the table: what its rows are, and how many of them the filters leave.
use super::Shell;
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::ThemeContext;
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
    let shown = &shell.view.shown;
    let [groups, files] = counts(
        shown.groups.len(),
        shown.listing.groups.len(),
        shown.files,
        cx.i18n(),
    );
    shell.title("groups-title", groups, Some(files), cx.theme())
}

#[cfg(test)]
#[path = "tests/groups_header.rs"]
mod tests;
