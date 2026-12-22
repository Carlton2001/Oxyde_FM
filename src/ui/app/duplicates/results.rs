use super::{presentation::Row, DuplicateWindow};
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::style::TabularFigures;
use crate::ui::theme::OxydeTheme;
use gpui::prelude::FluentBuilder;
use gpui::*;
use oxyde_search::commands::duplicates::DuplicateStage;

/// Space above each group card, and above the list's first and below its last row.
const CARD_GAP: Rems = rems(0.5);
/// Corner radius of a group card.
const CARD_RADIUS: Rems = rems(0.5625);
/// The uniform list's slot: a file row, or a group header under its gap.
const ROW_HEIGHT: f32 = 2.75;

impl DuplicateWindow {
    pub(super) fn render_results(
        &self,
        theme: OxydeTheme,
        system_icons: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut results = div()
            .id("duplicate-results")
            .flex_1()
            .min_h_0()
            .px(rems(1.0))
            .flex()
            .flex_col();
        if self.running {
            let progress = self.cancellation.1.lock().unwrap().clone();
            let mut a = FluentArgs::new();
            a.set(
                "current",
                crate::ui::format::format_number(progress.current as u64, cx.i18n().language()),
            );
            a.set(
                "total",
                crate::ui::format::format_number(progress.total as u64, cx.i18n().language()),
            );
            // Messages keep the space the cards leave above them.
            results = results.child(div().pt(CARD_GAP).tabular_figures().child(
                cx.i18n().text_with_args(
                    if progress.stage == DuplicateStage::Scanning {
                        Message::DuplicateScanning
                    } else {
                        Message::DuplicateHashing
                    },
                    &a,
                ),
            ));
        }
        if let Some(error) = &self.error {
            let mut a = FluentArgs::new();
            a.set("error", error.as_str());
            results = results.child(
                div()
                    .pt(CARD_GAP)
                    .text_color(theme.error)
                    .child(cx.i18n().text_with_args(Message::DuplicateFailed, &a)),
            );
        }
        let unreadable = self
            .cancellation
            .1
            .lock()
            .map_or(0, |progress| progress.unreadable);
        if !self.running && unreadable > 0 {
            let mut a = FluentArgs::new();
            a.set("count", unreadable);
            a.set(
                "number",
                crate::ui::format::format_number(unreadable as u64, cx.i18n().language()),
            );
            results = results.child(
                div()
                    .pt(CARD_GAP)
                    .text_color(theme.text_muted)
                    .child(cx.i18n().text_with_args(Message::DuplicateUnreadable, &a)),
            );
        }
        if self.filtered.is_empty() && !self.running && !self.filtering && self.error.is_none() {
            results = results.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(rems(1.0))
                    .text_color(theme.text_muted)
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .size(rems(3.0))
                            .text_color(theme.icon_disabled),
                    )
                    .child(div().max_w(rems(18.75)).text_center().child(cx.i18n().text(
                        if self.searched {
                            Message::DuplicateEmpty
                        } else {
                            Message::DuplicateIdle
                        },
                    ))),
            );
        }

        if self.result_rows.len == 0 {
            return results;
        }
        let source = cx.entity();
        let keys = cx.entity();
        results.child(
            div()
                .id("duplicate-result-list")
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .track_focus(&self.results_focus)
                .on_key_down(move |event, _, cx| {
                    if keys.update(cx, |view, cx| view.result_key(&event.keystroke, cx)) {
                        cx.stop_propagation();
                    }
                })
                .child(
                    uniform_list(
                        "duplicate-result-rows",
                        self.result_rows.len,
                        move |range, window, cx| {
                            source.update(cx, |view, cx| {
                                let cursor = view.keyboard_row(window);
                                range
                                    .filter_map(|index| {
                                        view.result_rows.row(index).map(|row| (index, row))
                                    })
                                    .map(|(index, row)| {
                                        let outlined = cursor == Some(index);
                                        match row {
                                            Row::Header {
                                                group,
                                                min_size,
                                                max_size,
                                                expanded,
                                            } => view.render_group_header(
                                                group, min_size, max_size, expanded, outlined,
                                                theme, cx,
                                            ),
                                            Row::File { group, file } => view.render_file_row(
                                                group,
                                                file,
                                                outlined,
                                                theme,
                                                system_icons,
                                                cx,
                                            ),
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            })
                        },
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // The last row keeps the space each card leaves above it.
                    .pb(CARD_GAP)
                    .track_scroll(&self.result_list),
                ),
        )
    }

    fn render_group_header(
        &self,
        index: usize,
        min_size: u64,
        max_size: u64,
        expanded: bool,
        outlined: bool,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let group = &self.groups[index];
        let mut args = FluentArgs::new();
        args.set("index", (index + 1) as i64);
        let min = crate::ui::format::format_size(min_size, false, true, cx.i18n().language());
        let size = if min_size == max_size {
            min
        } else {
            let mut range = FluentArgs::new();
            range.set("min", min);
            range.set(
                "max",
                crate::ui::format::format_size(max_size, false, true, cx.i18n().language()),
            );
            cx.i18n()
                .text_with_args(Message::DuplicateSizeRange, &range)
                .to_string()
        };
        let first_name = group
            .files
            .first()
            .map(|file| file.name.clone())
            .unwrap_or_default();
        let card = div()
            .id(("group", index))
            .h(rems(ROW_HEIGHT) - CARD_GAP)
            .w_full()
            .flex_none()
            .px(rems(0.75))
            .bg(theme.header)
            .rounded_t(CARD_RADIUS)
            .when(!expanded, |header| header.rounded_b(CARD_RADIUS))
            .border(rems(0.0625))
            .border_color(if outlined { theme.accent } else { theme.border })
            .hover(move |s| s.bg(theme.hover))
            .flex()
            .items_center()
            .gap(rems(0.75))
            .overflow_hidden()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(index, cx)))
            .child(
                svg()
                    .path(if expanded {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .flex_none()
                    .size(rems(1.0))
                    .text_color(theme.text),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .child(cx.i18n().text_with_args(Message::DuplicateGroup, &args)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .rounded(rems(0.75))
                    .px(rems(0.5))
                    .py(rems(0.125))
                    .min_w(rems(1.5))
                    .bg(theme.accent)
                    .text_color(theme.text_on_accent)
                    .text_size(rems(0.75))
                    .font_weight(FontWeight::MEDIUM)
                    .tabular_figures()
                    .child(crate::ui::format::format_number(
                        group.files.len() as u64,
                        cx.i18n().language(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text_muted)
                    .child(first_name),
            )
            .child(
                div()
                    .flex_none()
                    .px(rems(0.6))
                    .py(rems(0.2))
                    .rounded(rems(0.375))
                    .border(rems(0.0625))
                    .border_color(theme.border)
                    .bg(theme.active_background)
                    .text_size(rems(0.75))
                    .tabular_figures()
                    .child(size),
            );
        // Every row keeps the uniform slot; the card fills its lower part, folded or
        // not, so the space above it stays the same and an expanded header stays
        // attached to its files.
        div()
            .id(("group-row", index))
            .h(rems(ROW_HEIGHT))
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_end()
            .child(card)
    }

    fn render_file_row(
        &self,
        index: usize,
        file_index: usize,
        outlined: bool,
        theme: OxydeTheme,
        system_icons: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let files = &self.groups[index].files;
        let last = file_index + 1 == files.len();
        let file = &files[file_index];
        let target = file.path.clone();
        let parent = std::path::Path::new(&target)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let hover_path = target.clone();
        let hover_name = file.name.clone();
        let hover_parent = parent.clone();
        let tooltip = self
            .result_tooltip
            .as_ref()
            .filter(|(path, _)| path == &target)
            .map(|(_, view)| view.clone());

        div()
            .h(rems(ROW_HEIGHT))
            .flex_none()
            .w_full()
            .bg(theme.surface)
            // The card's sides continue under its header; the last row closes it.
            .border_l(rems(0.0625))
            .border_r(rems(0.0625))
            .when(last, |row| row.border_b(rems(0.0625)))
            .border_color(theme.border)
            .id(ElementId::Name(
                format!("duplicate-file-{index}-{file_index}").into(),
            ))
            .relative()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if !*hovered && this.hovered_result.as_ref() != Some(&hover_path) {
                    return;
                }
                this.tooltip_task = None;
                this.result_tooltip = None;
                if *hovered {
                    this.hovered_result = Some(hover_path.clone());
                    let path = hover_path.clone();
                    let name = hover_name.clone();
                    let parent = hover_parent.clone();
                    this.tooltip_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(500))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            if this.hovered_result.as_ref() == Some(&path) {
                                let view =
                                    crate::ui::components::tooltip::Tooltip::duplicate_result(
                                        name, parent, cx,
                                    );
                                this.result_tooltip = Some((path, view));
                                cx.notify();
                            }
                        });
                    }));
                } else if this.hovered_result.as_ref() == Some(&hover_path) {
                    this.hovered_result = None;
                }
                cx.notify();
            }))
            .child(
                canvas(
                    move |bounds, window, _| {
                        if let Some(view) = tooltip {
                            window.set_tooltip(AnyTooltip {
                                view,
                                mouse_position: point(
                                    bounds.left(),
                                    bounds.bottom() + crate::ui::scale::rem_pixels(rems(0.25)),
                                ),
                                check_visible_and_update: std::rc::Rc::new(move |_, window, _| {
                                    bounds.contains(&window.mouse_position())
                                }),
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .px(rems(1.0))
            // Rows of a group join without notches; the last one closes the card.
            .when(last, |row| row.rounded_b(CARD_RADIUS))
            // The keyboard's row, outlined over the card's sides.
            .when(outlined, |row| {
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .when(last, |outline| outline.rounded_b(CARD_RADIUS))
                        .border(rems(0.0625))
                        .border_color(theme.accent),
                )
            })
            .flex()
            .items_center()
            .gap(rems(0.75))
            .hover(move |s| s.bg(theme.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.reveal_result(target.clone(), cx)))
            .child(crate::ui::components::icons::render_file_icon(
                file.path.clone(),
                crate::ui::components::icons::entry_icon(file),
                rems(1.5),
                &theme,
                system_icons,
                true,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(file.name.clone()))
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "duplicate-parent-{index}-{file_index}"
                            )))
                            .text_color(theme.text_muted)
                            .text_size(rems(0.75))
                            .truncate()
                            .child(parent),
                    ),
            )
    }
}
