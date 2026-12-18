//! The options of a value written by a template: one value at a time, chosen among those
//! of the template when it has several.
use super::controls::labelled;
use super::fields::{Side, Slot};
use super::template::Names;
use super::{labels, BatchRenameWindow};
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_lib::commands::batch_rename::{DateFormat, Field, Part};

impl BatchRenameWindow {
    pub(super) fn render_value(&self, body: Div, side: Side, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let Some(template) = &self.templates[side as usize] else {
            return body;
        };
        let names: Vec<(usize, SharedString)> = template
            .values()
            .enumerate()
            .filter(|(_, part)| !matches!(part, Part::Current))
            .filter_map(|(index, part)| Some((index, cx.i18n().name(part)?.into())))
            .collect();
        let shown = self.shown_values[side as usize];
        let Some(value) = self.shown_value(side) else {
            return body;
        };
        let value = value.clone();
        let mut options = div()
            .flex()
            .flex_col()
            .gap(rems(0.5))
            .pl(rems(0.625))
            .border_l(rems(0.125))
            .border_color(theme.border);
        if names.len() > 1 {
            let mut choices = div().flex().flex_wrap().gap(rems(0.25));
            for (index, name) in names {
                let chosen = index == shown;
                choices = choices.child(
                    div()
                        .id(("batch-value", index * 2 + side as usize))
                        .px(rems(0.5))
                        .py(rems(0.1875))
                        .rounded(rems(0.25))
                        .text_size(rems(0.75))
                        .tab_index(0)
                        .focus_visible(move |style| style.border_color(theme.accent))
                        .border(rems(0.0625))
                        .border_color(theme.border)
                        .when(chosen, |chip| {
                            chip.bg(theme.selected)
                                .text_color(theme.accent)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!chosen, |chip| {
                            chip.hover(move |style| style.bg(theme.control_hover))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.shown_values[side as usize] = index;
                            this.sync_fields(window, cx);
                        }))
                        .child(name),
                );
            }
            options = options.child(choices);
        } else if matches!(value, Part::Current) {
            return body;
        }
        let options = match value {
            Part::Counter { style, .. } => {
                let label = cx.i18n().text(Message::BatchCounterStyle);
                let id = format!("batch-style-{}", side as usize);
                let select = self.select(id, labels::style(style), cx);
                let options = options.child(labelled(label, select, theme));
                let fields = [
                    self.field(Slot::Start(side), Message::BatchStart, cx),
                    self.field(Slot::Step(side), Message::BatchStep, cx),
                    self.field(Slot::Width(side), Message::BatchDigits, cx),
                ];
                let mut row = div().flex().gap(rems(0.5));
                for field in fields.into_iter().flatten() {
                    row = row.child(field.flex_1());
                }
                options.child(row)
            }
            Part::Date {
                field,
                format,
                missing,
                ..
            } => {
                let label = cx.i18n().text(Message::BatchFormat);
                let id = format!("batch-format-{}", side as usize);
                let shown = match format {
                    DateFormat::Custom => cx.i18n().text(Message::BatchCustomFormat).to_string(),
                    format => labels::format(format),
                };
                let select = self.select(id, shown, cx);
                let mut options = options.child(labelled(label, select, theme));
                if let Some(input) = self.inputs.get(&Slot::Pattern(side)).cloned() {
                    let label = cx.i18n().text(Message::BatchPattern);
                    let help = cx.i18n().text(Message::BatchPatternHelp);
                    options = options
                        .child(labelled(label, div().child(input), theme))
                        .child(
                            div()
                                .text_size(rems(0.75))
                                .text_color(theme.text_muted)
                                .child(help),
                        );
                }
                self.render_missing(options, side, field, &missing, cx)
            }
            Part::Value { field, missing } => {
                self.render_missing(options, side, field, &missing, cx)
            }
            _ => options,
        };
        body.child(options)
    }

    fn render_missing(
        &self,
        options: Div,
        side: Side,
        field: Field,
        missing: &oxyde_lib::commands::batch_rename::Missing,
        cx: &mut Context<Self>,
    ) -> Div {
        // Every entry has a name, a folder and a date of change.
        if matches!(
            field,
            Field::Stem | Field::Parent | Field::Modified | Field::Today
        ) {
            return options;
        }
        let theme = *cx.theme();
        let label = cx.i18n().text(Message::BatchIfMissing);
        let shown = labels::missing(missing, cx.i18n());
        let select = self.select(format!("batch-missing-{}", side as usize), shown, cx);
        let coverage = self.evaluation.coverage.get(&field);
        let coverage = coverage.filter(|_| !self.computing).map(|found| {
            let total = (0..self.paths.len()).filter(|row| self.is_included(*row));
            let mut args = FluentArgs::new();
            args.set("count", *found as i64);
            args.set("number", self.number(*found, cx));
            args.set("total", self.number(total.count(), cx));
            cx.i18n().text_with_args(Message::BatchCoverage, &args)
        });
        options
            .child(labelled(label, select, theme))
            .children(
                self.inputs
                    .get(&Slot::Fixed(side))
                    .cloned()
                    .map(|input| div().child(input)),
            )
            .children(coverage.map(|text| {
                div()
                    .text_size(rems(0.75))
                    .text_color(theme.text_muted)
                    .child(text)
            }))
    }
}
