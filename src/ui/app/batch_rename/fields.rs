//! The text fields of the rule unfolded. Each is a slot: what it edits, whatever the
//! rule's kind. A slot that remains keeps its field, its caret and its undo history.
use super::template::{Names, Template};
use super::{labels, BatchRenameWindow};
use crate::ui::components::input::{TextInput, TextInputOptions};
use crate::ui::i18n::I18nContext;
use gpui::*;
use oxyde_lib::commands::batch_rename::{Action, Missing, Part, Rule};
use std::path::PathBuf;

/// The template a rule writes, or the one written where its conditions do not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Side {
    Action,
    Otherwise,
}

impl Side {
    pub(super) const BOTH: [Self; 2] = [Self::Action, Self::Otherwise];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    Search,
    Text,
    Count,
    Position,
    Template(Side),
    Start(Side),
    Step(Side),
    Width(Side),
    /// The text written where the value is missing.
    Fixed(Side),
    Operand(usize),
}

fn number(text: &str) -> u64 {
    text.trim().parse().unwrap_or(0)
}

/// A count of characters as typed, within what the rule takes.
fn count(text: &str) -> u32 {
    number(text).min(255) as u32
}

impl BatchRenameWindow {
    pub(super) fn rule(&self) -> Option<&Rule> {
        self.recipe.rules.get(self.open?)
    }

    pub(super) fn rule_mut(&mut self) -> Option<&mut Rule> {
        self.recipe.rules.get_mut(self.open?)
    }

    /// The value of a template whose options show.
    pub(super) fn shown_value(&self, side: Side) -> Option<&Part> {
        let template = self.templates[side as usize].as_ref()?;
        template.values().nth(self.shown_values[side as usize])
    }

    /// What a slot's field should hold; `None` where the rule has no such slot.
    fn slot_text(&self, slot: Slot) -> Option<String> {
        let rule = self.rule()?;
        match (slot, &rule.action) {
            (Slot::Search, Action::Replace { search, .. }) => Some(search.clone()),
            (
                Slot::Text,
                Action::RemovePrefix(text)
                | Action::RemoveSuffix(text)
                | Action::RemoveBefore(text)
                | Action::RemoveAfter(text),
            ) => Some(text.clone()),
            (Slot::Count, Action::RemoveFirst(count) | Action::RemoveLast(count)) => {
                Some(count.to_string())
            }
            (Slot::Position, Action::Insert { position, .. }) => Some(position.to_string()),
            (Slot::Template(side), _) => {
                let template = self.templates[side as usize].as_ref()?;
                Some(template.text().to_owned())
            }
            (Slot::Start(side), _) => match self.shown_value(side)? {
                Part::Counter { start, .. } => Some(start.to_string()),
                _ => None,
            },
            (Slot::Step(side), _) => match self.shown_value(side)? {
                Part::Counter { step, .. } => Some(step.to_string()),
                _ => None,
            },
            (Slot::Width(side), _) => match self.shown_value(side)? {
                Part::Counter { width, .. } => Some(width.to_string()),
                _ => None,
            },
            (Slot::Fixed(side), _) => match self.shown_value(side)? {
                Part::Value {
                    missing: Missing::Literal(text),
                    ..
                }
                | Part::Date {
                    missing: Missing::Literal(text),
                    ..
                } => Some(text.clone()),
                _ => None,
            },
            (Slot::Operand(index), _) => {
                let condition = rule.conditions.get(index)?;
                labels::operand(&condition.test, condition.field)
            }
            _ => None,
        }
    }

    fn slots(&self) -> Vec<(Slot, String)> {
        let mut slots = vec![Slot::Search, Slot::Text, Slot::Count, Slot::Position];
        for side in Side::BOTH {
            slots.extend([
                Slot::Template(side),
                Slot::Start(side),
                Slot::Step(side),
                Slot::Width(side),
                Slot::Fixed(side),
            ]);
        }
        let conditions = self.rule().map_or(0, |rule| rule.conditions.len());
        slots.extend((0..conditions).map(Slot::Operand));
        slots
            .into_iter()
            .filter_map(|slot| Some((slot, self.slot_text(slot)?)))
            .collect()
    }

    /// A field says what its slot holds, a number being typed included.
    fn agrees(slot: Slot, shown: &str, wanted: &str) -> bool {
        match slot {
            Slot::Count | Slot::Position | Slot::Start(_) | Slot::Step(_) | Slot::Width(_) => {
                shown == wanted || (shown.trim().is_empty() && matches!(wanted, "0" | "1"))
            }
            _ => shown == wanted,
        }
    }

    /// Gives each slot of the open rule its field. Not from within a field's own update.
    pub(super) fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let slots = self.slots();
        self.inputs
            .retain(|slot, _| slots.iter().any(|(kept, _)| kept == slot));
        for (slot, text) in slots {
            if let Some(input) = self.inputs.get(&slot) {
                input.update(cx, |input, cx| {
                    if !Self::agrees(slot, input.content(), &text) {
                        input.set_content(text, cx);
                    }
                });
                continue;
            }
            let options = TextInputOptions {
                tokens: matches!(slot, Slot::Template(_)),
                appearance: match slot {
                    Slot::Search | Slot::Template(_) => {
                        crate::ui::components::input::InputAppearance::Embedded
                    }
                    _ => Default::default(),
                },
                ..Default::default()
            };
            let input =
                self.text_field(text, options, window, cx, move |this, text, window, cx| {
                    this.typed(slot, text, window, cx);
                });
            self.inputs.insert(slot, input);
        }
        cx.notify();
    }

    /// A field of this window: Escape and the text menu are the window's.
    pub(super) fn text_field(
        &mut self,
        text: String,
        options: TextInputOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
        typed: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
    ) -> Entity<TextInput> {
        self.submitted_field(text, options, window, cx, typed, |_, _, _| {})
    }

    pub(super) fn submitted_field(
        &mut self,
        text: String,
        options: TextInputOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
        typed: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
        submit: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Entity<TextInput> {
        let this = cx.entity().downgrade();
        let (change, enter, escape, menu) = (this.clone(), this.clone(), this.clone(), this);
        let submit = std::rc::Rc::new(submit);
        cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                text,
                move |text, window, cx| {
                    let _ = change.update(cx, |this, cx| typed(this, text, window, cx));
                },
                // After the field's own update, which reading it would collide with.
                move |window, cx| {
                    let (enter, submit) = (enter.clone(), submit.clone());
                    window.defer(cx, move |window, cx| {
                        let _ = enter.update(cx, |this, cx| submit(this, window, cx));
                    });
                },
                move |window, cx| {
                    let escape = escape.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = escape.update(cx, |this, cx| this.escape(window, cx));
                    });
                },
                move |input, selected, position, _, cx| {
                    let _ = menu.update(cx, |this, cx| {
                        this.open_text_menu(input, selected, position, cx)
                    });
                },
                options,
                window,
            )
        })
    }

    /// A field of the open rule changed.
    fn typed(&mut self, slot: Slot, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        match slot {
            Slot::Template(side) => return self.template_typed(side, text, window, cx),
            Slot::Start(side) | Slot::Step(side) | Slot::Width(side) | Slot::Fixed(side) => {
                self.change_value(side, |part| match part {
                    Part::Counter { start, step, width } => match slot {
                        Slot::Start(_) => *start = number(text),
                        Slot::Step(_) => *step = number(text).max(1),
                        _ => *width = number(text).clamp(1, 20) as u8,
                    },
                    Part::Value { missing, .. } | Part::Date { missing, .. } => {
                        *missing = Missing::Literal(text.to_owned());
                    }
                    _ => {}
                });
            }
            Slot::Operand(index) => {
                let condition = self
                    .rule_mut()
                    .and_then(|rule| rule.conditions.get_mut(index));
                if let Some(condition) = condition {
                    condition.test = labels::with_operand(&condition.test, condition.field, text);
                }
            }
            Slot::Search | Slot::Text | Slot::Count | Slot::Position => {
                let Some(rule) = self.rule_mut() else {
                    return;
                };
                match &mut rule.action {
                    Action::Replace { search, .. } => *search = text.to_owned(),
                    Action::RemovePrefix(value)
                    | Action::RemoveSuffix(value)
                    | Action::RemoveBefore(value)
                    | Action::RemoveAfter(value) => *value = text.to_owned(),
                    Action::RemoveFirst(value) | Action::RemoveLast(value) => *value = count(text),
                    Action::Insert { position, .. } => *position = count(text),
                    _ => {}
                }
            }
        }
        self.refresh(cx);
    }

    fn template_typed(
        &mut self,
        side: Side,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut template) = self.templates[side as usize].take() else {
            return;
        };
        let corrected = template.edit(text, cx.i18n());
        // The options shown become those of the value just inserted.
        let last = template.values().count().saturating_sub(1);
        let shown = &mut self.shown_values[side as usize];
        *shown = template.inserted().unwrap_or(*shown).min(last);
        self.templates[side as usize] = Some(template);
        self.write_template(side);
        let this = cx.entity().downgrade();
        let field = self.inputs.get(&Slot::Template(side)).cloned();
        // The field is in the middle of its own update.
        window.defer(cx, move |window, cx| {
            if let (Some((text, caret)), Some(field)) = (corrected, field) {
                field.update(cx, |field, cx| field.correct(text, caret, cx));
            }
            let _ = this.update(cx, |this, cx| this.sync_fields(window, cx));
        });
        self.refresh(cx);
    }

    /// Puts the template edited back in its rule.
    pub(super) fn write_template(&mut self, side: Side) {
        let Some(parts) = self.templates[side as usize].as_ref().map(Template::parts) else {
            return;
        };
        let Some(rule) = self.rule_mut() else {
            return;
        };
        match side {
            Side::Action => {
                if let Some(template) = rule.action.template_mut() {
                    *template = parts;
                }
            }
            Side::Otherwise => rule.otherwise = Some(parts),
        }
    }

    /// Changes the options of the value shown.
    pub(super) fn change_value(&mut self, side: Side, change: impl FnOnce(&mut Part)) {
        let index = self.shown_values[side as usize];
        let template = self.templates[side as usize].as_mut();
        if let Some(part) = template.and_then(|template| template.value_mut(index)) {
            change(part);
            self.write_template(side);
        }
    }

    /// Reads the open rule's templates again, after the rule changed as a whole.
    fn read_templates(&mut self, cx: &App) {
        let names: &dyn Names = cx.i18n();
        let read = self.rule().map(|rule| {
            let captures = Self::template_of(&rule.action);
            let action = rule
                .action
                .template()
                .map(|parts| Template::new(parts, captures == Some(true), names));
            let otherwise = rule.otherwise.as_ref();
            [
                action,
                otherwise.map(|parts| Template::new(parts, false, names)),
            ]
        });
        self.templates = read.unwrap_or_default();
        self.shown_values = [0, 0];
    }

    /// Unfolds one rule, folding the other; `None` folds all.
    pub(super) fn unfold(
        &mut self,
        rule: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = rule.filter(|rule| *rule < self.recipe.rules.len());
        self.inputs.clear();
        self.read_templates(cx);
        self.sync_fields(window, cx);
    }

    /// Follows a change of the open rule that is not typing.
    pub(super) fn rule_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_templates(cx);
        self.sync_fields(window, cx);
        self.refresh(cx);
    }

    /// Puts the keyboard in the first field of the open rule.
    pub(super) fn focus_rule(&self, window: &mut Window, cx: &mut Context<Self>) {
        let order = [
            Slot::Search,
            Slot::Text,
            Slot::Count,
            Slot::Position,
            Slot::Template(Side::Action),
        ];
        if let Some(input) = order.iter().find_map(|slot| self.inputs.get(slot)) {
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
        }
    }

    /// Opens the correction of one name, its stem selected.
    pub(super) fn edit_name(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.evaluation.rows.get(row);
        let (Some(state), None) = (state, &self.publishing) else {
            return;
        };
        let name = state.name.clone();
        let stem = if state.directory {
            name.len()
        } else {
            let length = name.rfind('.').filter(|dot| *dot > 0);
            length.unwrap_or(name.len())
        };
        let options = TextInputOptions {
            appearance: crate::ui::components::input::InputAppearance::Inline,
            submit_on_outside: true,
            initial_selection: Some(0..stem),
            ..Default::default()
        };
        let input = self.submitted_field(
            name,
            options,
            window,
            cx,
            |_, _, _, _| {},
            |this, window, cx| {
                let Some((row, input)) = this.editing.take() else {
                    return;
                };
                let name = input.read(cx).content().to_owned();
                this.correct_name(row, name, cx);
                window.focus(&this.table_focus, cx);
            },
        );
        let focus = input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        self.editing = Some((row, input));
        self.move_cursor(row, cx);
    }

    /// Keeps a name typed by hand; the proposed one typed again changes nothing.
    fn correct_name(&mut self, row: usize, name: String, cx: &mut Context<Self>) {
        let proposed = self.evaluation.rows.get(row);
        if proposed.is_some_and(|row| !row.manual && row.name == name && row.problem.is_none()) {
            return;
        }
        if let Some(path) = self.paths.get(row).cloned() {
            self.forget_linked(row);
            self.manual.insert(path, name);
            self.refresh(cx);
        }
    }

    /// Gives rows back to the rules.
    pub(super) fn recompute(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        for row in rows {
            self.forget_linked(*row);
        }
        self.refresh(cx);
    }

    /// Linked files share one correction: the last one typed.
    fn forget_linked(&mut self, row: usize) {
        let states = &self.evaluation.rows;
        let group = states.get(row).and_then(|state| state.group);
        let linked = states.iter().zip(self.paths.iter()).enumerate();
        let linked: Vec<PathBuf> = linked
            .filter(|(index, (state, _))| {
                *index == row || (group.is_some() && state.group == group)
            })
            .map(|(_, (_, path))| path.clone())
            .collect();
        for path in linked {
            self.manual.remove(&path);
        }
    }
}
