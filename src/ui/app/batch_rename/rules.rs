//! The rules: a list of cards, one unfolded in place with its settings.
use super::controls::{check_box, glyph, icon_button, labelled, link};
use super::fields::{Side, Slot};
use super::labels::{self, Kind};
use super::BatchRenameWindow;
use crate::ui::components::input::{self, FieldEdge};
use crate::ui::components::regex_field::{self, Syntax};
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::elements::segmented::{segment, segmented, SegmentPlace};
use crate::ui::format::size_units;
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_lib::commands::batch_rename::{Action, Condition, Field, Part, Rule, Test};

/// A rule dragged to another place.
struct DraggedRule(usize);

pub(super) struct DraggedTitle(pub(super) SharedString);

impl Render for DraggedTitle {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        div()
            .px(rems(0.75))
            .py(rems(0.375))
            .rounded(rems(0.375))
            .border(rems(0.0625))
            .border_color(theme.accent)
            .bg(theme.surface)
            .text_color(theme.text)
            .text_size(rems(0.8125))
            .child(self.0.clone())
    }
}

impl BatchRenameWindow {
    pub(super) fn add_rule(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        // The rule the window opens with makes way for the first one chosen.
        if self.recipe.rules == super::library::blank().rules {
            self.recipe.rules.clear();
        }
        self.recipe.rules.push(Rule::new(action));
        self.unfold(Some(self.recipe.rules.len() - 1), window, cx);
        self.focus_rule(window, cx);
        self.refresh(cx);
    }

    fn remove_rule(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.recipe.rules.len() {
            self.recipe.rules.remove(index);
            self.unfold(None, window, cx);
            window.focus(&self.focus, cx);
            self.refresh(cx);
        }
    }

    /// Moves a rule, which stays unfolded if it was.
    fn move_rule(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let count = self.recipe.rules.len();
        if from == to || from >= count || to >= count {
            return;
        }
        let rule = self.recipe.rules.remove(from);
        self.recipe.rules.insert(to, rule);
        self.open = self.open.map(|open| {
            if open == from {
                to
            } else if from < open && open <= to {
                open - 1
            } else if to <= open && open < from {
                open + 1
            } else {
                open
            }
        });
        self.refresh(cx);
    }

    pub(super) fn change_condition(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Condition),
    ) {
        let rule = self.rule_mut();
        if let Some(condition) = rule.and_then(|rule| rule.conditions.get_mut(index)) {
            change(condition);
        }
        self.sync_fields(window, cx);
        self.refresh(cx);
    }

    pub(super) fn render_rules(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let mut list = div().flex().flex_col().gap(rems(0.5));
        for (index, rule) in self.recipe.rules.iter().enumerate() {
            list = list.child(self.render_rule(index, rule, window, cx));
        }
        list.when(self.recipe.rules.is_empty(), |list| {
            list.child(
                div()
                    .py(rems(1.0))
                    .text_color(theme.text_muted)
                    .child(cx.i18n().text(Message::BatchNoRule)),
            )
        })
    }

    fn render_rule(
        &self,
        index: usize,
        rule: &Rule,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = *cx.theme();
        let open = self.open == Some(index);
        let error = self.evaluation.recipe_error.as_ref();
        let error = error.filter(|error| error.rule() == Some(index));
        let title = cx.i18n().text(Kind::of(&rule.action).label());
        let title: SharedString = format!("{}. {title}", index + 1).into();
        let dragged = title.clone();
        let summary = labels::summary(rule, cx.i18n());
        let header = div()
            .id(("batch-rule-title", index))
            .flex()
            .items_center()
            .gap(rems(0.625))
            .px(rems(0.75))
            .py(rems(0.5))
            .tab_index(0)
            .rounded(rems(0.4375))
            .hover(move |style| style.bg(theme.hover))
            .focus_visible(move |style| style.border_color(theme.accent))
            .on_click(cx.listener(move |this, _, window, cx| {
                let next = (this.open != Some(index)).then_some(index);
                this.unfold(next, window, cx);
            }))
            .on_drag(DraggedRule(index), move |_, _, _, cx| {
                let title = dragged.clone();
                cx.new(|_| DraggedTitle(title))
            })
            .child(check_box(
                ("batch-rule-enabled", index),
                rule.enabled,
                false,
                cx,
                move |this, _, cx| {
                    if let Some(rule) = this.recipe.rules.get_mut(index) {
                        rule.enabled = !rule.enabled;
                        this.refresh(cx);
                    }
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!rule.enabled, |text| text.opacity(0.5))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(title),
                    )
                    .when(!open, |text| {
                        text.child(
                            div()
                                .mt(rems(0.125))
                                .text_size(rems(0.75))
                                .text_color(theme.text_muted)
                                .truncate()
                                .child(summary),
                        )
                    }),
            )
            .when(error.is_some(), |header| {
                header.child(glyph("icons/triangle-exclamation-point.svg", theme.error))
            })
            .child(glyph(
                if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                theme.text,
            ));
        div()
            .id(("batch-rule", index))
            .rounded(rems(0.5))
            .border(rems(0.0625))
            .border_color(if error.is_some() {
                theme.error
            } else {
                theme.border
            })
            .bg(theme.header)
            .drag_over::<DraggedRule>(move |style, _, _, _| style.border_color(theme.accent))
            .on_drop(cx.listener(move |this, dragged: &DraggedRule, _, cx| {
                this.move_rule(dragged.0, index, cx);
            }))
            .child(header)
            .when(open, |card| {
                card.child(self.render_settings(index, rule, window, cx))
            })
    }

    fn render_settings(
        &self,
        index: usize,
        rule: &Rule,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *cx.theme();
        let last = index + 1 == self.recipe.rules.len();
        let mut body = div()
            .flex()
            .flex_col()
            .gap(rems(0.625))
            .px(rems(0.75))
            .pb(rems(0.625));
        body = self.render_action(body, &rule.action, window, cx);
        let label = cx.i18n().text(Message::BatchAppliesTo);
        let shown = labels::rule_scope(rule.scope, None, cx.i18n());
        let select = self.select("batch-rulescope", shown, cx);
        body = body.child(labelled(label, select, theme));
        if let Some(error) = &self.evaluation.recipe_error {
            if error.rule() == Some(index) {
                let mut args = FluentArgs::new();
                args.set("error", error.to_string());
                let text = cx.i18n().text_with_args(Message::BatchRuleError, &args);
                body = body.child(div().text_color(theme.error).child(text));
            }
        }
        body = self.render_conditions(body, rule, window, cx);
        let (up, down, delete) = (
            cx.i18n().text(Message::BatchMoveUp),
            cx.i18n().text(Message::BatchMoveDown),
            cx.i18n().text(Message::BatchDeleteRule),
        );
        // The next step of the condition, or the way to one.
        let next = if rule.conditions.is_empty() {
            self.add_condition(cx)
        } else if rule.otherwise.is_none() {
            let label = cx.i18n().text(Message::BatchAddOtherwise);
            link(
                "batch-add-otherwise",
                "icons/plus.svg",
                label,
                cx,
                |this, window, cx| {
                    if let Some(rule) = this.rule_mut() {
                        rule.otherwise = Some(vec![Part::Current]);
                    }
                    this.rule_changed(window, cx);
                },
            )
        } else {
            let label = cx.i18n().text(Message::BatchRemoveOtherwise);
            link(
                "batch-remove-otherwise",
                "icons/x.svg",
                label,
                cx,
                |this, window, cx| {
                    if let Some(rule) = this.rule_mut() {
                        rule.otherwise = None;
                    }
                    this.rule_changed(window, cx);
                },
            )
        };
        body.child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.125))
                .child(next.ml(rems(-0.375)))
                .child(div().flex_1())
                .child(icon_button(
                    "batch-rule-up",
                    "icons/arrow-up.svg",
                    up,
                    index > 0,
                    cx,
                    move |this, _, cx| this.move_rule(index, index - 1, cx),
                ))
                .child(icon_button(
                    "batch-rule-down",
                    "icons/arrow-down.svg",
                    down,
                    !last,
                    cx,
                    move |this, _, cx| this.move_rule(index, index + 1, cx),
                ))
                .child(icon_button(
                    "batch-rule-delete",
                    "icons/trash.svg",
                    delete,
                    true,
                    cx,
                    move |this, window, cx| this.remove_rule(index, window, cx),
                )),
        )
    }

    /// A field under its name.
    pub(super) fn field(&self, slot: Slot, label: Message, cx: &App) -> Option<Div> {
        let input = self.inputs.get(&slot)?.clone();
        Some(labelled(cx.i18n().text(label), input, *cx.theme()))
    }

    fn render_action(
        &self,
        mut body: Div,
        action: &Action,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *cx.theme();
        let text = |message| cx.i18n().text(message);
        let kind = Kind::of(action);
        if let Action::Replace {
            regex,
            case_sensitive,
            all,
            ..
        } = action
        {
            let (regex, case_sensitive, all) = (*regex, *case_sensitive, *all);
            let labels = [
                text(Message::BatchFind),
                text(Message::BatchMatchCase),
                text(Message::BatchAll),
            ];
            let [find, case, every] = labels;
            if let Some(input) = self.inputs.get(&Slot::Search) {
                let switch = regex_field::switch("batch-regex", regex, cx)
                    .tab_index(0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(Rule {
                            action: Action::Replace { regex, .. },
                            ..
                        }) = this.rule_mut()
                        {
                            *regex = !*regex;
                            let captures = *regex;
                            // The text typed stays; only its dollars are read otherwise.
                            if let Some(template) = &mut this.templates[Side::Action as usize] {
                                template.set_captures(captures);
                            }
                            this.write_template(Side::Action);
                        }
                        this.sync_fields(window, cx);
                        this.refresh(cx);
                    }));
                let id: SharedString = "batch-help".into();
                let help = regex.then(|| {
                    let open = self.menu.as_ref().is_some_and(|menu| menu.id == id);
                    let help = regex_field::help_button(id.clone(), Syntax::Replace, open, cx);
                    self.lists(help, &id, cx)
                });
                let field = input::field_frame(input, window, cx)
                    .child(switch)
                    .child(regex_field::editor(input, regex))
                    .children(help);
                body = body.child(labelled(find, field, theme));
            }
            body = self.render_template(body, Side::Action, Message::BatchWith, window, cx);
            return body
                .child(
                    self.check("batch-case", case, case_sensitive, cx, |this, _, cx| {
                        if let Some(Rule {
                            action: Action::Replace { case_sensitive, .. },
                            ..
                        }) = this.rule_mut()
                        {
                            *case_sensitive = !*case_sensitive;
                        }
                        this.refresh(cx);
                    }),
                )
                .child(self.check("batch-all", every, all, cx, |this, _, cx| {
                    if let Some(Rule {
                        action: Action::Replace { all, .. },
                        ..
                    }) = this.rule_mut()
                    {
                        *all = !*all;
                    }
                    this.refresh(cx);
                }));
        }
        if let Action::Clean {
            separators,
            accents,
        } = action
        {
            let (separators, accents) = (*separators, *accents);
            let note = text(Message::BatchCleanNote);
            let (spaces, plain) = (
                text(Message::BatchSeparatorsToSpaces),
                text(Message::BatchRemoveAccents),
            );
            return body
                .child(div().text_color(theme.text_muted).child(note))
                .child(
                    self.check("batch-separators", spaces, separators, cx, |this, _, cx| {
                        if let Some(Rule {
                            action: Action::Clean { separators, .. },
                            ..
                        }) = this.rule_mut()
                        {
                            *separators = !*separators;
                        }
                        this.refresh(cx);
                    }),
                )
                .child(
                    self.check("batch-accents", plain, accents, cx, |this, _, cx| {
                        if let Some(Rule {
                            action: Action::Clean { accents, .. },
                            ..
                        }) = this.rule_mut()
                        {
                            *accents = !*accents;
                        }
                        this.refresh(cx);
                    }),
                );
        }
        if kind != Kind::Compose {
            let (label, shown) = (
                text(match kind {
                    Kind::Case => Message::BatchCaseChoice,
                    Kind::Remove => Message::BatchRemoveWhat,
                    Kind::Pad => Message::BatchNumbers,
                    _ => Message::BatchPlace,
                }),
                text(labels::variant(action)),
            );
            let select = self.select("batch-variant", shown, cx);
            let choice = labelled(label, select, theme).flex_1();
            let count = match kind {
                Kind::Pad => Message::BatchDigits,
                _ => Message::BatchCount,
            };
            let numbers = [
                self.field(Slot::Position, Message::BatchPosition, cx),
                self.field(Slot::Count, count, cx),
            ];
            let numbers: Vec<Div> = numbers.into_iter().flatten().collect();
            // Two numbers go under the choice, where both have room.
            if numbers.len() > 1 {
                body = body.child(choice).child(
                    div()
                        .flex()
                        .gap(rems(0.5))
                        .children(numbers.into_iter().map(|number| number.flex_1())),
                );
            } else {
                let numbers = numbers
                    .into_iter()
                    .map(|number| number.w(rems(6.0)).flex_none());
                body = body.child(div().flex().gap(rems(0.5)).child(choice).children(numbers));
            }
        }
        body = body.children(self.field(Slot::Text, Message::BatchText, cx));
        let label = match kind {
            Kind::Compose => Message::BatchNewName,
            _ => Message::BatchText,
        };
        self.render_template(body, Side::Action, label, window, cx)
    }

    /// The template's field, its button listing the values, and the value's options.
    fn render_template(
        &self,
        body: Div,
        side: Side,
        label: Message,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(input) = self.inputs.get(&Slot::Template(side)) else {
            return body;
        };
        let theme = *cx.theme();
        let tooltip = cx.i18n().text(Message::BatchInsertField);
        let id: SharedString = format!("batch-field-{}", side as usize).into();
        let insert = input::field_option(id.clone(), FieldEdge::Trailing, false, &theme)
            .child(input::field_button_icon(
                "icons/circle-plus.svg",
                false,
                &theme,
            ))
            .fixed_tooltip(Tooltip::text(tooltip));
        let field = input::field_frame(input, window, cx)
            .child(div().flex_1().min_w_0().h_full().child(input.clone()))
            .child(self.lists(insert, &id, cx));
        let body = body.child(labelled(cx.i18n().text(label), field, theme));
        self.render_value(body, side, cx)
    }

    fn render_conditions(
        &self,
        mut body: Div,
        rule: &Rule,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if rule.conditions.is_empty() {
            return body;
        }
        let theme = *cx.theme();
        body = body.child(div().h(rems(0.0625)).bg(theme.border)).child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.5))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::MEDIUM)
                        .child(cx.i18n().text(Message::BatchCondition)),
                )
                .when(rule.conditions.len() > 1, |row| {
                    let mut choice = segmented("batch-any", None, theme);
                    for (place, (any, message)) in
                        [(false, Message::BatchEvery), (true, Message::BatchAny)]
                            .into_iter()
                            .enumerate()
                    {
                        choice = choice.child(
                            segment(("batch-any", place), rule.any == any, true, theme)
                                .place(place, 2)
                                .tab_index(0)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(rule) = this.rule_mut() {
                                        rule.any = any;
                                    }
                                    this.refresh(cx);
                                }))
                                .child(cx.i18n().text(message)),
                        );
                    }
                    row.child(choice)
                }),
        );
        for (index, condition) in rule.conditions.iter().enumerate() {
            let field = cx.i18n().text(labels::field(condition.field));
            let test = cx.i18n().text(labels::test(&condition.test));
            let remove = cx.i18n().text(Message::BatchRemoveCondition);
            let source = self.select(format!("batch-source-{index}"), field, cx);
            let test = self.select(format!("batch-test-{index}"), test, cx);
            let operand = self.inputs.get(&Slot::Operand(index)).cloned();
            let unit = match labels::unit(condition.field) {
                Some((_, unit)) if operand.is_some() => unit,
                _ => "",
            };
            let unit = match condition.field {
                Field::Size if !unit.is_empty() => size_units(cx.i18n().language())[1],
                _ => unit,
            };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(rems(0.25))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(rems(0.25))
                            .child(source)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(rems(0.25))
                                    .child(div().flex_1().min_w_0().child(test))
                                    .children(
                                        operand.map(|input| div().flex_1().min_w_0().child(input)),
                                    )
                                    .when(!unit.is_empty(), |row| {
                                        row.child(div().text_color(theme.text_muted).child(unit))
                                    }),
                            ),
                    )
                    .child(icon_button(
                        ("batch-condition-remove", index),
                        "icons/x.svg",
                        remove,
                        true,
                        cx,
                        move |this, window, cx| {
                            if let Some(rule) = this.rule_mut() {
                                if index < rule.conditions.len() {
                                    rule.conditions.remove(index);
                                }
                                if rule.conditions.is_empty() {
                                    rule.otherwise = None;
                                }
                            }
                            this.rule_changed(window, cx);
                        },
                    )),
            );
        }
        body = body.child(self.add_condition(cx).ml(rems(-0.375)));
        self.render_template(body, Side::Otherwise, Message::BatchOtherwise, window, cx)
    }

    fn add_condition(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = cx.i18n().text(Message::BatchAddCondition);
        link(
            "batch-add-condition",
            "icons/plus.svg",
            label,
            cx,
            |this, window, cx| {
                if let Some(rule) = this.rule_mut() {
                    rule.conditions.push(Condition {
                        field: Field::Stem,
                        test: Test::Contains(String::new()),
                    });
                }
                this.sync_fields(window, cx);
                let last = this.rule().map_or(0, |rule| rule.conditions.len());
                if let Some(input) = this.inputs.get(&Slot::Operand(last.saturating_sub(1))) {
                    let focus = input.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                }
                this.refresh(cx);
            },
        )
    }
}
