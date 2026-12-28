use super::controls::{action_label, automatic_badge, button, choose, tag};
use super::rules::{ancestors, decision, kept_with, outcome, parent, replaceable};
use crate::app::{OxydeApp, PendingFileOperation};
use crate::components::icons::{entry_icon, render_file_icon};
use crate::format::{date_format, format_date, format_number, format_size};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::{ConflictAction, FileEntry};

pub(super) fn conflict_icon(
    entry: &FileEntry,
    size: Rems,
    system: bool,
    large: bool,
    cx: &App,
) -> AnyElement {
    let icon = entry_icon(entry);
    div()
        .size(size)
        .flex_none()
        .child(render_file_icon(
            entry.path.clone(),
            icon,
            size,
            cx.theme(),
            system,
            large,
        ))
        .into_any_element()
}
/// A label and its value, the value going under the label when the card is too narrow
/// for both, so a long date never runs past the card.
fn metadata(label: SharedString, value: String, highlight: bool, cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .min_w_0()
        .items_center()
        .gap_x(rems(0.5))
        .child(
            div()
                .whitespace_nowrap()
                .text_color(cx.theme().text_muted)
                .child(cx.i18n().before_value(&label)),
        )
        .child(
            div()
                .whitespace_nowrap()
                .text_color(if highlight {
                    cx.theme().accent
                } else {
                    cx.theme().text
                })
                .child(value),
        )
}
fn card(
    entry: &FileEntry,
    other: &FileEntry,
    source: bool,
    system: bool,
    cx: &App,
) -> impl IntoElement {
    let t = *cx.theme();
    let newer = entry.modified > other.modified.saturating_add(super::rules::SAME_TIME_MS);
    let warning = newer && entry.size < other.size;
    let mut badges = div().flex().flex_none().items_center().gap(rems(0.5));
    if newer {
        let color = if warning { t.error } else { t.accent };
        badges = badges.child(tag(Message::ConflictNewer, color, cx));
    }
    if entry.size > other.size {
        badges = badges.child(tag(Message::ConflictLarger, t.success_text, cx));
    }
    let mut size = format_size(entry.size, entry.is_dir, true, cx.i18n().language());
    if entry.is_dir && (entry.folders_count.is_some() || entry.files_count.is_some()) {
        let count = entry.folders_count.unwrap_or(0) + entry.files_count.unwrap_or(0);
        let mut args = FluentArgs::new();
        args.set("count", count);
        args.set("formatted", format_number(count, cx.i18n().language()));
        let count = cx.i18n().text_with_args(Message::ConflictItems, &args);
        size.push_str(&format!(" {count}"));
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(rems(0.75))
        .p(rems(1.0))
        .rounded(rems(0.75))
        .bg(if newer {
            t.active_background.blend(t.accent.opacity(0.04))
        } else {
            t.active_background.blend(t.header.opacity(0.8))
        })
        .border(rems(0.0625))
        .border_color(if newer { t.accent } else { t.border })
        .when(newer, |d| d.shadow(crate::style::rem_shadow(false)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .min_h(rems(1.25))
                .gap(rems(0.5))
                .text_size(rems(0.6875))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if newer {
                    t.accent.opacity(0.8)
                } else {
                    t.text_muted.opacity(0.75)
                })
                .child(
                    div().whitespace_nowrap().child(
                        cx.i18n()
                            .text(if source {
                                Message::ConflictSource
                            } else {
                                Message::ConflictTarget
                            })
                            .to_uppercase(),
                    ),
                )
                .child(badges),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(rems(1.25))
                .child(
                    div()
                        .size(rems(3.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(conflict_icon(entry, rems(2.5), system, true, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rems(0.25))
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_ellipsis()
                                .child(entry.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_x(rems(1.5))
                                .gap_y(rems(0.125))
                                .child(metadata(
                                    cx.i18n().text(Message::ColumnSize),
                                    size,
                                    entry.size > other.size,
                                    cx,
                                ))
                                .child(metadata(
                                    cx.i18n().text(Message::ColumnModified),
                                    format_date(entry.modified, date_format(cx)),
                                    newer,
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .text_size(rems(0.75))
                                .text_color(t.text_muted.opacity(0.6))
                                .text_ellipsis()
                                .child(parent(&entry.path).to_string()),
                        ),
                ),
        )
}
pub(super) fn render_comparison(
    pending: &PendingFileOperation,
    system: bool,
    handle: &Entity<OxydeApp>,
    buttons: &super::ConflictButtons,
    cx: &App,
) -> Div {
    let t = *cx.theme();
    let current = &pending.conflicts[pending.dialog.selected];
    let mut comparison = div()
        .flex()
        .flex_col()
        .gap(rems(0.25))
        .child(card(&current.source, &current.target, true, system, cx))
        .child(
            div()
                .text_center()
                .text_size(rems(0.625))
                .text_color(t.text_muted)
                .child("VS"),
        )
        .child(card(&current.target, &current.source, false, system, cx));
    let path = current.source.path.as_str();
    // What a folder kept with another one holds has no decision of its own.
    let kept = kept_with(&pending.dialog, path);
    let inherited = kept.or_else(|| {
        let decided = |path: &&str| pending.dialog.resolutions.contains_key(*path);
        ancestors(path).find(decided).filter(|_| !decided(&path))
    });
    if let Some((parent, action)) =
        inherited.and_then(|parent| Some((parent, decision(&pending.dialog, parent)?)))
    {
        let mut args = FluentArgs::new();
        args.set("parent", parent);
        args.set("action", cx.i18n().text(action_label(action)).to_string());
        comparison = comparison.child(
            div()
                .text_size(rems(0.75))
                .text_color(t.text_muted)
                .child(cx.i18n().text_with_args(Message::ConflictInherited, &args)),
        );
    }
    if let Some(action) = outcome(&pending.dialog, current) {
        comparison = comparison.child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.5))
                .when(
                    kept.is_none() && pending.dialog.automatic.contains(path),
                    |d| d.child(automatic_badge(cx)),
                )
                .px(rems(0.75))
                .py(rems(0.5))
                .rounded_md()
                .border(rems(0.0625))
                .border_color(t.border)
                .bg(t.selected)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.accent)
                .child(cx.i18n().text(action_label(action))),
        );
    }
    // A choice that does not apply keeps its place, and the keyboard's.
    let (open, replaces) = (kept.is_none(), replaceable(current));
    let choice = |id, action, focus: &FocusHandle| {
        let applies = open && (replaces || action != ConflictAction::Replace);
        let primary = if replaces {
            ConflictAction::Replace
        } else {
            ConflictAction::KeepBoth
        };
        let button = button(
            id,
            action_label(action),
            open && action == primary,
            focus,
            handle.clone(),
            move |h, cx| {
                if applies {
                    choose(h, action, false, cx);
                }
            },
            cx,
        );
        on_surface(button.when(!applies, |d| d.opacity(0.5)), t)
    };
    comparison = comparison.child(
        crate::components::dialog::button_row(
            div(),
            vec![
                buttons.skip.clone(),
                buttons.keep.clone(),
                buttons.replace.clone(),
            ],
        )
        .flex()
        .justify_center()
        .gap(rems(0.75))
        .p(rems(0.75))
        .mt(rems(0.5))
        .rounded_md()
        .border(rems(0.0625))
        .border_color(t.border)
        .bg(t.surface)
        .child(choice("conflict-skip", ConflictAction::Skip, &buttons.skip))
        .child(choice(
            "conflict-keep-both",
            ConflictAction::KeepBoth,
            &buttons.keep,
        ))
        .child(choice(
            "conflict-replace",
            ConflictAction::Replace,
            &buttons.replace,
        )),
    );
    comparison
}

/// A button on the panel's surface: its focus ring's gap takes that surface.
fn on_surface(button: Stateful<Div>, t: crate::theme::OxydeTheme) -> Stateful<Div> {
    button.focus_visible(move |s| s.shadow(crate::elements::focus_ring::shadows(&t, t.surface)))
}
