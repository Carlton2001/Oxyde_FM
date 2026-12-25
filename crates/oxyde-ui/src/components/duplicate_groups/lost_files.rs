//! What another program took from the group consulted: said over its copies, or in their
//! place once the group has none left.
use super::Shell;
use crate::app::duplicate_tab::LostFiles;
use crate::app::results::Roots;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text::display;
use oxyde_search::commands::duplicates::Loss;

/// Files named one by one over the copies left, or once the group is gone; more are only
/// counted.
const MOST_NAMED: (usize, usize) = (2, 5);

/// « “beach.jpg” is no longer in Photos/2025 »
fn named(path: &str, loss: Loss, roots: &Roots, i18n: &I18n) -> SharedString {
    let whole = std::path::Path::new(path);
    let folder = roots.folder(path);
    // A file of the searched folder itself: the whole path of that folder names it.
    let folder = if folder.is_empty() {
        whole.parent().unwrap_or(whole).to_string_lossy()
    } else {
        folder
    };
    let name = whole.file_name().unwrap_or_default().to_string_lossy();
    let mut args = FluentArgs::new();
    args.set("name", display(&name));
    args.set("folder", display(&folder));
    i18n.text_with_args(
        match loss {
            Loss::Gone => Message::DuplicateLostFile,
            Loss::Changed => Message::DuplicateChangedFile,
        },
        &args,
    )
}

/// A line for each file lost, or for their number beyond `most`.
fn lines(lost: &LostFiles, most: usize, roots: &Roots, i18n: &I18n) -> Vec<SharedString> {
    if lost.files.len() <= most {
        let named = |(path, loss): &(String, Loss)| named(path, *loss, roots, i18n);
        return lost.files.iter().map(named).collect();
    }
    let mut args = FluentArgs::new();
    args.set("count", lost.files.len());
    args.set(
        "number",
        format_number(lost.files.len() as u64, i18n.language()),
    );
    vec![i18n.text_with_args(Message::DuplicateLostFiles, &args)]
}

/// The paths of the files lost, on lines of their own.
fn paths(lost: &LostFiles) -> String {
    let paths: Vec<_> = lost.files.iter().map(|(path, _)| display(path)).collect();
    paths.join("\n")
}

/// The losses, each after a warning sign, with the whole paths under the pointer. Beyond `most`,
/// they are only counted.
fn warning(
    shell: &Shell,
    lost: &LostFiles,
    most: usize,
    theme: &OxydeTheme,
    i18n: &I18n,
) -> Stateful<Div> {
    let sign = || {
        svg()
            .path("icons/triangle-exclamation-point.svg")
            .size(rems(0.875))
            .flex_none()
            .text_color(theme.warning_text)
    };
    let lines = lines(lost, most, &shell.view.shown.listing.roots, i18n);
    div()
        .id(shell.id("lost"))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(rems(0.375))
        .text_color(theme.warning_text)
        .fixed_tooltip(Tooltip::text(paths(lost)))
        .children(lines.into_iter().map(|line| {
            div()
                .flex()
                .items_center()
                .gap(rems(0.375))
                .child(sign())
                .child(div().min_w_0().truncate().child(line))
        }))
}

/// Over the copies left, on lines of its own: a narrow pane has no room beside their title.
pub(super) fn notice(shell: &Shell, cx: &App) -> Option<impl IntoElement> {
    let lost = shell.view.lost_copies()?;
    let theme = *cx.theme();
    Some(
        shell
            .takes_keyboard(div())
            .flex_none()
            .flex()
            .px(rems(1.0))
            .py(rems(0.375))
            .bg(theme.surface)
            .border_b(rems(0.0625))
            .border_color(theme.border)
            .text_size(rems(0.8125))
            .child(warning(shell, lost, MOST_NAMED.0, &theme, cx.i18n())),
    )
}

/// In place of the copies: why the group consulted is no longer in the table.
pub(super) fn explanation(shell: &Shell, cx: &App) -> Option<impl IntoElement> {
    let lost = shell.view.lost_group()?;
    let theme = *cx.theme();
    let i18n = cx.i18n();
    Some(
        shell
            .takes_keyboard(div())
            .flex_1()
            .min_h_0()
            .px(rems(1.0))
            .pt(rems(2.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(rems(0.5))
            .bg(shell.background(&theme))
            .text_size(rems(0.8125))
            .text_color(theme.text)
            .child(i18n.text(Message::DuplicateGroupOver))
            .child(warning(shell, lost, MOST_NAMED.1, &theme, i18n).max_w_full()),
    )
}

#[cfg(test)]
#[path = "tests/lost_files.rs"]
mod tests;
