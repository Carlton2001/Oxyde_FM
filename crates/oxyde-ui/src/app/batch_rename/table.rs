//! The list: each entry's current and new names, side by side, with what changes between
//! them and what is wrong.
use super::controls::{check_box, glyph, icon_button};
use super::differences::differences;
use super::{labels, BatchRenameWindow};
use crate::components::icons;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::i18n::{I18nContext, Message};
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text;
use oxyde_fs::commands::batch_rename::RowResult;
use std::ops::Range;

/// Rows dragged to another place of the list.
struct DraggedRows(Vec<usize>);

/// Room for the correction field in a row.
pub(super) const ROW: Rems = rems(2.0);
/// Beside the rows, as in a pane's list: a gap on the left, and one before the scrollbar's
/// room on the right.
const ROWS_LEFT: Rems = rems(0.5);
const ROWS_RIGHT: Rems = rems(crate::style::DETAILS_HORIZONTAL_PADDING.0 - ROWS_LEFT.0);
/// A row's outline, drawn for the keyboard and drops, always takes its room.
const OUTLINE: Rems = rems(0.0625);
const CHECK: Rems = rems(2.25);
const FOLDER: Rems = rems(10.0);

/// A name with some parts set apart.
fn marked(name: &str, parts: Vec<Range<usize>>, style: HighlightStyle) -> StyledText {
    let parts = parts.into_iter().map(|part| (part, style));
    StyledText::new(SharedString::from(name.to_owned())).with_highlights(parts)
}

/// A short remark on a name, such as where its date comes from.
fn remark(
    id: ElementId,
    label: SharedString,
    tooltip: SharedString,
    theme: OxydeTheme,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .max_w(rems(9.0))
        .px(rems(0.375))
        .rounded(rems(0.25))
        .bg(theme.badge_surface)
        .text_color(theme.text_muted)
        .text_size(rems(0.6875))
        .child(div().truncate().child(label))
        .fixed_tooltip(Tooltip::text(tooltip))
}

impl BatchRenameWindow {
    /// Checks, unchecks or tells both, for the rows shown.
    pub(super) fn checked_rows(&self) -> (bool, bool) {
        let mut rows = self.visible.iter().map(|row| self.is_included(*row));
        let Some(first) = rows.next() else {
            return (false, false);
        };
        let mixed = rows.any(|row| row != first);
        (first && !mixed, mixed)
    }

    /// `apart` from the bar above, whose border no longer closes the header.
    pub(super) fn render_header(&self, apart: bool, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let (checked, mixed) = self.checked_rows();
        let names = self.names.clone();
        let title = |message| {
            div()
                .px(rems(0.5))
                .truncate()
                .child(cx.i18n().text(message))
        };
        let (before, after) = (title(Message::BatchBefore), title(Message::BatchAfter));
        let folder = title(Message::BatchParent);
        div()
            .flex_none()
            .h(crate::style::COLUMN_HEADER_HEIGHT)
            // The rows' cells start inside their outline.
            .pl(rems(ROWS_LEFT.0 + OUTLINE.0))
            .pr(rems(ROWS_RIGHT.0 + OUTLINE.0))
            .flex()
            .items_center()
            .bg(theme.header)
            .when(apart, |header| header.border_t(rems(0.0625)))
            .border_b(rems(0.0625))
            .border_color(theme.border)
            .text_size(rems(0.75))
            .text_color(theme.text_muted)
            .child(
                div()
                    .w(CHECK)
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(check_box(
                        "batch-check-all",
                        checked,
                        mixed,
                        cx,
                        move |this, _, cx| {
                            let rows = this.visible.clone();
                            this.include(&rows, !checked, cx);
                        },
                    )),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        canvas(move |bounds, _, _| names.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(div().w(relative(self.split)).min_w_0().child(before))
                    .child(self.render_names_edge(cx))
                    .child(div().flex_1().min_w_0().child(after)),
            )
            .when(self.several_folders(), |header| {
                header.child(div().w(FOLDER).flex_none().child(folder))
            })
    }

    pub(super) fn render_list(&self, cx: &mut Context<Self>) -> Div {
        let source = cx.entity();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("batch-list")
                    .flex_1()
                    .min_h_0()
                    .pl(ROWS_LEFT)
                    .pr(ROWS_RIGHT)
                    .flex()
                    .flex_col()
                    .track_focus(&self.table_focus)
                    .tab_index(0)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.list_key(&event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        uniform_list(
                            "batch-rows",
                            self.visible.len(),
                            move |range, window, cx| {
                                source.update(cx, |this, cx| {
                                    let folders = this.several_folders();
                                    let system = this
                                        .owner
                                        .upgrade()
                                        .is_some_and(|owner| owner.read(cx).use_system_icons());
                                    range
                                        .filter_map(|place| this.visible.get(place).copied())
                                        .filter_map(|row| {
                                            this.render_row(row, folders, system, window, cx)
                                        })
                                        .collect::<Vec<_>>()
                                })
                            },
                        )
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .track_scroll(&self.list_scroll),
                    ),
            )
            .child(self.render_scrollbar(cx))
    }

    fn render_row(
        &self,
        row: usize,
        folders: bool,
        system: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = *cx.theme();
        let path = self.paths.get(row)?;
        let state = self.evaluation.rows.get(row)?;
        let included = self.is_included(row);
        let selected = self.selected.contains(&row);
        let focused = self.table_focus.is_focused(window) && window.last_input_was_keyboard();
        let cursor = focused && self.cursor == Some(row);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let encoded = path_text::encode(path);
        let icon = icons::get_icon_type(&name, state.directory, Some(&encoded), false, false);
        let icon = icons::render_file_icon(encoded, icon, rems(1.0), &theme, system, false);
        let different = included && state.changed && state.problem.is_none();
        let (old, new) = match different {
            true => differences(&name, &state.name),
            false => Default::default(),
        };
        let removed = HighlightStyle {
            color: Some(theme.text_muted),
            strikethrough: Some(StrikethroughStyle {
                thickness: px(1.0),
                color: None,
            }),
            ..Default::default()
        };
        let before = div()
            .w(relative(self.split))
            .min_w_0()
            .px(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.5))
            .child(div().flex_none().child(icon))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(marked(&name, old, removed)),
            );
        let edited = self.editing.as_ref().map(|correction| correction.row);
        let dragged = (edited.is_none() && self.publishing.is_none()).then(|| {
            let rows = self.targets(row);
            let title: SharedString = match rows.len() {
                1 => name.to_string().into(),
                count => {
                    let mut args = crate::i18n::FluentArgs::new();
                    args.set("count", count);
                    args.set("number", self.number(count, cx));
                    cx.i18n().text_with_args(Message::DragItems, &args)
                }
            };
            (DraggedRows(rows), title)
        });
        let after = match &self.editing {
            Some(correction) if correction.row == row => div()
                .flex_1()
                .min_w_0()
                .h(rems(1.75))
                .pr(rems(0.25))
                .child(correction.input.clone()),
            _ => self.render_new_name(row, state, included, new, theme, cx),
        };
        let folder = folders.then(|| {
            let parent = path.parent().unwrap_or(path);
            let shown = path_text::display(&path_text::encode(parent)).to_string();
            let short = parent.file_name().unwrap_or(parent.as_os_str());
            div()
                .id(("batch-folder", row))
                .relative()
                .w(FOLDER)
                .flex_none()
                .px(rems(0.5))
                .text_color(theme.text_muted)
                .child(div().truncate().child(short.to_string_lossy().into_owned()))
                .fixed_tooltip(Tooltip::text(shown))
        });
        Some(
            div()
                .id(("batch-row", row))
                .relative()
                .h(ROW)
                .w_full()
                .flex()
                .items_center()
                .border(OUTLINE)
                .border_color(if cursor {
                    theme.accent
                } else {
                    transparent_black()
                })
                // As in the main list, a thin gap above and below keeps the rows of a
                // multiple selection apart. The outline's room makes that gap.
                .when(selected, |line| {
                    line.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(-OUTLINE)
                            .right(-OUTLINE)
                            .bg(theme.selected),
                    )
                })
                .when(!selected, |line| {
                    line.hover(move |style| style.bg(theme.hover))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.press_row(row, event, window, cx)
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if this.pressed.take() == Some(row) {
                            this.move_cursor(row, cx);
                        }
                    }),
                )
                .when_some(dragged, |line, (rows, title)| {
                    line.on_drag(rows, move |_, _, _, cx| {
                        let title = title.clone();
                        cx.new(|_| super::rules::DraggedTitle(title))
                    })
                })
                .drag_over::<DraggedRows>(move |style, _, _, _| style.border_color(theme.accent))
                .on_drop(cx.listener(move |this, dragged: &DraggedRows, _, cx| {
                    this.pressed = None;
                    this.move_rows(&dragged.0, row, cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        window.focus(&this.table_focus, cx);
                        if this.selected.contains(&row) {
                            this.point_at(row, cx);
                        } else {
                            this.move_cursor(row, cx);
                        }
                        this.open_row_menu(row, Some(event.position), cx);
                    }),
                )
                .child(
                    div().w(CHECK).flex_none().flex().justify_center().child(
                        // The keyboard checks the rows with Space, in the list itself.
                        check_box(
                            ("batch-check", row),
                            included,
                            false,
                            cx,
                            move |this, _, cx| {
                                let rows = this.targets(row);
                                this.include(&rows, !included, cx);
                            },
                        )
                        .tab_stop(false),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .when(!included, |names| names.opacity(0.5))
                        .child(before)
                        .child(after),
                )
                .children(folder),
        )
    }

    /// The new name, then its remarks or what is wrong with it.
    fn render_new_name(
        &self,
        row: usize,
        state: &RowResult,
        included: bool,
        new: Vec<Range<usize>>,
        theme: OxydeTheme,
        cx: &App,
    ) -> Div {
        let i18n = cx.i18n();
        let after = div()
            .flex_1()
            .min_w_0()
            .px(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.375));
        if !included {
            return after.child(
                div()
                    .text_color(theme.text_muted)
                    .child(i18n.text(Message::BatchExcludedRow)),
            );
        }
        let problem = state.problem.as_ref().map(|problem| {
            let other = |row: usize| {
                let path = self.paths.get(row);
                let name = path.and_then(|path| path.file_name()).unwrap_or_default();
                name.to_string_lossy().into_owned()
            };
            let text = SharedString::from(labels::problem(problem, other, i18n));
            let detail = labels::problem_detail(problem, i18n).map(SharedString::from);
            (text.clone(), detail.unwrap_or(text))
        });
        if let Some((problem, detail)) = problem {
            let path = self.paths.get(row).and_then(|path| path.file_name());
            let proposed = path.is_some_and(|name| name.to_string_lossy() != state.name);
            return after
                .child(glyph("icons/triangle-exclamation-point.svg", theme.error))
                .when(proposed, |after| {
                    after.child(
                        div()
                            .min_w_0()
                            .flex_shrink(1.0)
                            .truncate()
                            .child(state.name.clone()),
                    )
                })
                .child(
                    div()
                        .id(("batch-problem", row))
                        .relative()
                        .min_w_0()
                        .flex_1()
                        .text_color(theme.error)
                        .child(div().truncate().child(problem))
                        .fixed_tooltip(Tooltip::text(detail)),
                );
        }
        let added = HighlightStyle {
            color: Some(theme.accent),
            font_weight: Some(FontWeight::MEDIUM),
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                color: None,
                wavy: false,
            }),
            ..Default::default()
        };
        let different = state.changed;
        let mut after = after.child(
            div()
                .min_w_0()
                .truncate()
                .when(!different, |name| name.text_color(theme.text_muted))
                .child(marked(&state.name, new, added)),
        );
        if state.manual {
            after = after.child(remark(
                ("batch-manual", row).into(),
                i18n.text(Message::BatchManual),
                i18n.text(Message::BatchManualHelp),
                theme,
            ));
        }
        if let Some((wanted, used)) = state.substitutions.first() {
            let mut args = crate::i18n::FluentArgs::new();
            args.set("field", i18n.text(labels::field(*wanted)).to_string());
            args.set("other", i18n.text(labels::field(*used)).to_string());
            after = after.child(remark(
                ("batch-fallback", row).into(),
                i18n.text(labels::field(*used)),
                i18n.text_with_args(Message::BatchFallbackHelp, &args),
                theme,
            ));
        }
        if state.adapted {
            after = after.child(remark(
                ("batch-adapted", row).into(),
                i18n.text(Message::BatchAdapted),
                i18n.text(Message::BatchAdaptedHelp),
                theme,
            ));
        }
        after
    }

    fn press_row(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A press in the correction field is the field's.
        if self
            .editing
            .as_ref()
            .is_some_and(|correction| correction.row == row)
        {
            return;
        }
        window.focus(&self.table_focus, cx);
        self.pressed = None;
        if event.click_count == 2 {
            cx.stop_propagation();
            window.prevent_default();
            self.edit_name(row, window, cx);
        } else if event.modifiers.shift {
            self.select_to(row, cx);
        } else if event.modifiers.control {
            if !self.selected.remove(&row) {
                self.selected.insert(row);
            }
            self.anchor = row;
            self.point_at(row, cx);
        } else if self.selected.contains(&row) && self.selected.len() > 1 {
            // The selection stays for a drag; a click alone selects the row on release.
            self.pressed = Some(row);
            self.anchor = row;
            self.point_at(row, cx);
        } else {
            self.move_cursor(row, cx);
        }
    }

    /// How the rules made the cursor's name, one after the other.
    pub(super) fn render_steps(&self, cx: &mut Context<Self>) -> Option<Div> {
        let row = self.cursor.filter(|_| self.steps_shown)?;
        let name = self.paths.get(row)?.file_name()?.to_string_lossy();
        let theme = *cx.theme();
        let close = cx.i18n().text(Message::Close);
        let title = crate::components::tool_window::section(
            cx.i18n().text(Message::BatchStepsTitle),
            Some("icons/list-ordered.svg"),
            cx,
        );
        let mut lines = div()
            .id("batch-steps")
            .max_h(rems(11.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(rems(0.25))
            .child(div().truncate().child(name.into_owned()));
        for step in &self.steps {
            let action = self.request.recipe.rules.get(step.rule);
            let action = action.map(|rule| labels::Kind::of(&rule.action).label());
            let label = action
                .map(|label| cx.i18n().text(label))
                .unwrap_or_default();
            let note = labels::branch(step.branch).map(|note| cx.i18n().text(note));
            let (_, part) = differences(&step.before, &step.after);
            let added = HighlightStyle {
                color: Some(theme.accent),
                ..Default::default()
            };
            lines = lines.child(
                div()
                    .flex()
                    .gap(rems(0.5))
                    .child(
                        div()
                            .w(rems(10.0))
                            .flex_none()
                            .truncate()
                            .text_color(theme.text_muted)
                            .child(format!("{}. {label}", step.rule + 1)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(marked(&step.after, part, added)),
                    )
                    .children(note.map(|note| {
                        div()
                            .flex_none()
                            .text_color(theme.text_muted)
                            .child(format!("({note})"))
                    })),
            );
        }
        Some(
            div()
                .flex_none()
                .border_t(rems(0.0625))
                .border_color(theme.border)
                .bg(theme.header)
                .px(rems(1.0))
                .py(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.375))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(title)
                        .child(icon_button(
                            "batch-steps-close",
                            "icons/x.svg",
                            close,
                            true,
                            cx,
                            |this, _, cx| {
                                this.steps_shown = false;
                                this.refresh_steps(cx);
                                cx.notify();
                            },
                        )),
                )
                .child(lines),
        )
    }
}
