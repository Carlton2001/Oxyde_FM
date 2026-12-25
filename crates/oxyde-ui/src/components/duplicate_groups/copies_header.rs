//! The strip over the copies listed: the group they are of, how much each takes, and
//! whether their contents are known to be the same.
use super::Shell;
use crate::app::duplicate_tab::{group_size_text, Group};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::button::Button;
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::DuplicateContent;

/// « 3 copies of 34.9 MB », « 2 names for a single file of 34.9 MB », or « 3 files, from the
/// smallest to the largest size » for those that are no copies.
fn summary(group: &Group, one_file: bool, i18n: &I18n) -> SharedString {
    let size = group_size_text(group.sizes, i18n);
    let number = format_number(group.copies() as u64, i18n.language());
    let mut args = FluentArgs::new();
    args.set("count", group.copies());
    args.set("number", number.clone());
    args.set("size", size.clone());
    if one_file {
        return i18n.text_with_args(Message::DuplicateNamesOf, &args);
    }
    let same_size = group.sizes.0 == group.sizes.1;
    if group.content != DuplicateContent::Different && same_size {
        return i18n.text_with_args(Message::DuplicateCopiesOf, &args);
    }
    args.set("file_count", group.copies());
    args.set("file_number", number);
    let files = i18n.text_with_args(Message::DuplicateFiles, &args);
    SharedString::from(format!("{files}, {size}"))
}

/// « Files in group “beach.jpg” »
fn title(name: &str, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("name", oxyde_core::utils::path_text::display(name));
    i18n.text_with_args(Message::DuplicateGroupFiles, &args)
}

pub(super) fn render(shell: &Shell, cx: &App) -> Option<AnyElement> {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    if let Some(lost) = shell.view.lost_group() {
        let title = title(&lost.name, i18n);
        return Some(
            shell
                .title("copies-title", title, None, &theme)
                .into_any_element(),
        );
    }
    let group = shell.view.selected_group()?;
    let one_file = shell.view.is_one_file(group);
    let comparing = shell.tab.compared_groups().contains(&group.id.0);
    let content = match group.content {
        // One file is the same as itself.
        _ if one_file => None,
        DuplicateContent::NotCompared => {
            let (handle, pane, rank) = (shell.handle.clone(), shell.pane_id.to_owned(), group.id.0);
            let button = Button::new(shell.id("compare"))
                .label(i18n.text(if comparing {
                    Message::DuplicateComparing
                } else {
                    Message::DuplicateCompare
                }))
                .label_size(12.0)
                .on_click(move |_, cx| {
                    handle.update(cx, |this, cx| {
                        this.toggle_duplicate_comparison(&pane, rank, cx)
                    })
                });
            Some(
                div()
                    .id(shell.id("compare-hint"))
                    .flex_none()
                    .when(comparing, |cell| {
                        cell.fixed_tooltip(Tooltip::text(i18n.text(Message::DuplicateCompareStop)))
                    })
                    .child(button)
                    .into_any_element(),
            )
        }
        DuplicateContent::Identical => Some(
            div()
                .flex_none()
                .text_color(theme.text_muted)
                .child(i18n.text(Message::DuplicateIdentical))
                .into_any_element(),
        ),
        DuplicateContent::Different => Some(
            div()
                .flex_none()
                .text_color(theme.warning_text)
                .child(i18n.text(Message::DuplicateDifferent))
                .into_any_element(),
        ),
    };
    Some(
        shell
            .title(
                "copies-title",
                title(&group.name, i18n),
                Some(summary(group, one_file, i18n)),
                &theme,
            )
            .child(div().flex_1())
            .children(content)
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "tests/copies_header.rs"]
mod tests;
