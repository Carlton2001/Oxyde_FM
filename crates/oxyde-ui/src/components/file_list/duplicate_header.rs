//! The header of a group of duplicates: the name its copies share, how many there are, and
//! whether their contents are known to be the same. It selects nothing: a group is not to
//! be deleted whole.
use super::group_header;
use crate::app::OxydeApp;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::date_groups::GroupKey;
use crate::format::{format_number, format_size};
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::OxydeTheme;
use gpui::{prelude::*, *};
use oxyde_platform_api::models::{DuplicateContent, FileEntry};

/// What a header says of its files.
struct Summary {
    name: String,
    count: usize,
    size: String,
    content: DuplicateContent,
}

impl Summary {
    /// `None` without files, which no group is.
    fn of(files: &[FileEntry], members: &[usize], i18n: &I18n) -> Option<Self> {
        let first = files.get(*members.first()?)?;
        let sizes = members.iter().map(|index| files[*index].size);
        let (min, max) = (sizes.clone().min()?, sizes.max()?);
        let shown = |size| format_size(size, false, true, i18n.language());
        let size = if min == max {
            shown(min)
        } else {
            let mut args = FluentArgs::new();
            args.set("min", shown(min));
            args.set("max", shown(max));
            i18n.text_with_args(Message::DuplicateSizeRange, &args)
                .to_string()
        };
        Some(Self {
            name: oxyde_core::utils::path_text::display(&first.name),
            count: members.len(),
            size,
            content: first.duplicate.unwrap_or_default().content,
        })
    }

    /// « 3 copies », or « 3 files » for those that turned out not to be copies.
    fn count_text(&self, i18n: &I18n) -> SharedString {
        let mut args = FluentArgs::new();
        let number = format_number(self.count as u64, i18n.language());
        if self.content == DuplicateContent::Different {
            args.set("file_count", self.count);
            args.set("file_number", number);
            i18n.text_with_args(Message::DuplicateFiles, &args)
        } else {
            args.set("count", self.count);
            args.set("number", number);
            i18n.text_with_args(Message::DuplicateCopies, &args)
        }
    }
}

pub(super) fn render(
    key: GroupKey,
    files: &[FileEntry],
    members: &[usize],
    collapsed: bool,
    comparing: bool,
    pane_id: String,
    handle: Entity<OxydeApp>,
    height: f32,
    cx: &mut App,
) -> AnyElement {
    let theme = *OxydeTheme::global(cx);
    let Some(summary) = Summary::of(files, members, cx.i18n()) else {
        return div().h(px(height)).into_any_element();
    };
    let GroupKey::Duplicate { group, part } = key else {
        return div().h(px(height)).into_any_element();
    };
    let id = format!("{pane_id}-{group}-{part}");
    let (compare, compare_pane) = (handle.clone(), pane_id.clone());
    let content = match summary.content {
        DuplicateContent::NotCompared => div()
            .id(SharedString::from(format!("duplicate-compare-{id}")))
            .px(rems(0.5))
            .py(rems(0.0625))
            .rounded(rems(0.25))
            .border(rems(0.0625))
            .border_color(theme.border)
            .bg(theme.surface)
            .text_color(if comparing {
                theme.text_muted
            } else {
                theme.text
            })
            .hover(move |style| style.bg(theme.control_hover))
            .when(comparing, |button| {
                button.fixed_tooltip(Tooltip::text(cx.i18n().text(Message::DuplicateCompareStop)))
            })
            // The press stays on the button: it does not fold the group.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                compare.update(cx, |view, cx| {
                    view.activate_pane(&compare_pane, cx);
                    view.focus_handle.focus(window, cx);
                    view.toggle_duplicate_comparison(&compare_pane, group, cx);
                });
            })
            .child(cx.i18n().text(if comparing {
                Message::DuplicateComparing
            } else {
                Message::DuplicateCompare
            }))
            .into_any_element(),
        DuplicateContent::Identical => div()
            .text_color(theme.text_muted)
            .child(cx.i18n().text(Message::DuplicateIdentical))
            .into_any_element(),
        DuplicateContent::Different => div()
            .text_color(theme.warning_text)
            .child(cx.i18n().text(Message::DuplicateDifferent))
            .into_any_element(),
    };
    div()
        .id(SharedString::from(format!("duplicate-group-{id}")))
        .flex_none()
        .h(px(height))
        .w_full()
        .flex()
        .items_center()
        .gap(rems(0.5))
        .px(rems(0.5))
        .text_size(rems(0.8125))
        .text_color(theme.text)
        .border_b(rems(0.0625))
        .border_color(theme.border)
        .bg(theme.header)
        .hover(|style| style.bg(theme.control_hover))
        .on_mouse_down(
            MouseButton::Left,
            group_header::toggle(GroupKey::Duplicate { group, part }, pane_id, handle),
        )
        .child(group_header::chevron(collapsed, theme))
        .child(
            div()
                .id(SharedString::from(format!("duplicate-name-{id}")))
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .fixed_tooltip(Tooltip::text(summary.name.clone()))
                .child(summary.name.clone()),
        )
        .child(group_header::badge(summary.count_text(cx.i18n()), theme))
        .child(
            div()
                .flex_none()
                .text_size(rems(0.75))
                .text_color(theme.text_muted)
                .tabular_figures()
                .child(summary.size),
        )
        .child(div().flex_none().text_size(rems(0.75)).child(content))
        .into_any_element()
}

#[cfg(test)]
#[path = "tests/duplicate_header.rs"]
mod tests;
