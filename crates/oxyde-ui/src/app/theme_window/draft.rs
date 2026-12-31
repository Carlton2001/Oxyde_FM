//! The user theme being edited, previewed live in every window until it is saved or dropped.

use super::{PickerPart, ThemeWindow};
use crate::components::input::{TextInput, TextInputOptions};
use crate::elements::color_picker::{self, Hsv};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::{choice_colors, CustomTheme, OxydeTheme, ThemeChoice, ThemeId};
use gpui::*;
use oxyde_config::models::custom_theme::{format_hex_color, parse_hex_color};

pub(super) struct ThemeDraft {
    /// The saved theme being changed; `None` for a new one.
    pub(super) id: Option<String>,
    pub(super) base: ThemeId,
    pub(super) name: String,
    pub(super) name_input: Entity<TextInput>,
    /// Same order as `ThemeSeed::colors`.
    pub(super) colors: [u32; 6],
    pub(super) hex_inputs: Vec<Entity<TextInput>>,
    /// Seed edited by the picker.
    pub(super) active: usize,
    /// Kept apart from `colors` so the hue survives grays and black.
    pub(super) hsv: Hsv,
    /// Name and colors as the editor opened on them.
    opened: (String, [u32; 6]),
    /// Entering a code field selects its seed; leaving it rewrites it from its color.
    _settle: Vec<Subscription>,
}

impl ThemeDraft {
    /// Whether leaving the editor would lose something.
    pub(super) fn is_modified(&self) -> bool {
        self.opened.0 != self.name || self.opened.1 != self.colors
    }

    /// A new theme can be saved as it opened.
    pub(super) fn can_save(&self) -> bool {
        self.id.is_none() || self.is_modified()
    }
}

/// What the gallery calls `choice`.
pub(super) fn theme_name(choice: &ThemeChoice, custom: &[CustomTheme], cx: &App) -> SharedString {
    match choice {
        ThemeChoice::Builtin(id) => builtin_label(*id, cx),
        ThemeChoice::Custom(id) => custom
            .iter()
            .find(|theme| &theme.id == id)
            .map(|theme| theme.name.clone().into())
            .unwrap_or_default(),
    }
}

/// Label of a built-in theme, as the gallery shows it.
pub(super) fn builtin_label(id: ThemeId, cx: &App) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("name", id.name());
    cx.i18n().text_with_args(
        if id.is_light() {
            Message::ThemeLight
        } else {
            Message::ThemeDark
        },
        &args,
    )
}

impl ThemeWindow {
    /// Edits `choice` when it is the user's, or starts a new theme from it: from a built-in
    /// one, and for a copy (`as_new`).
    pub(super) fn start_draft(
        &mut self,
        choice: ThemeChoice,
        as_new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let app = owner.read(cx);
        let custom = app.custom_themes();
        let colors = choice_colors(&choice, custom);
        let (id, base, name) = match &choice {
            ThemeChoice::Custom(id) => {
                let Some(theme) = custom.iter().find(|theme| &theme.id == id) else {
                    return;
                };
                if as_new {
                    (None, theme.base(), copy_name(&theme.name, custom))
                } else {
                    (Some(id.clone()), theme.base(), theme.name.clone())
                }
            }
            ThemeChoice::Builtin(id) => (None, *id, new_name(builtin_label(*id, cx), cx)),
        };
        let handle = cx.entity().downgrade();
        let name_input = cx.new(|cx| {
            let change = handle.clone();
            let enter = handle.clone();
            let escape = handle.clone();
            TextInput::new(
                cx,
                "",
                name.clone(),
                move |value, _, cx| {
                    let _ = change.update(cx, |this, cx| {
                        if let Some(draft) = &mut this.draft {
                            draft.name = value.into();
                        }
                        cx.notify();
                    });
                },
                move |_, cx| {
                    let _ = enter.update(cx, |this, cx| this.save_draft(cx));
                },
                move |window, cx| {
                    let _ = escape.update(cx, |this, cx| this.leave_draft(window, cx));
                },
                |_, _, _, _, _| {},
                TextInputOptions::default(),
                window,
            )
        });
        let hex_inputs: Vec<Entity<TextInput>> = (0..6)
            .map(|index| {
                let change = handle.clone();
                let enter = handle.clone();
                let escape = handle.clone();
                cx.new(|cx| {
                    let input = cx.entity().downgrade();
                    TextInput::new(
                        cx,
                        "#rrggbb",
                        format_hex_color(colors[index]),
                        move |value, _, cx| {
                            let parsed = parse_hex_color(value);
                            let _ = change.update(cx, |this, cx| {
                                if let Some(color) = parsed {
                                    this.set_color(index, color, false, cx);
                                }
                            });
                            // The input is being updated: mark it once this change is done.
                            if parsed.is_none() {
                                let input = input.clone();
                                cx.defer(move |cx| {
                                    let _ = input.update(cx, |input, cx| input.mark_invalid(cx));
                                });
                            }
                        },
                        move |_, cx| {
                            let _ = enter.update(cx, |this, cx| this.save_draft(cx));
                        },
                        move |window, cx| {
                            let _ = escape.update(cx, |this, cx| this.leave_draft(window, cx));
                        },
                        |_, _, _, _, _| {},
                        TextInputOptions::default(),
                        window,
                    )
                })
            })
            .collect();
        // Reaching a code, by Tab or a click, edits its seed in the picker.
        let settle = hex_inputs
            .iter()
            .enumerate()
            .flat_map(|(index, input)| {
                let focus = input.read(cx).focus_handle.clone();
                [
                    cx.on_focus(&focus, window, move |this, _, cx| {
                        this.select_color(index, cx)
                    }),
                    cx.on_focus_out(&focus, window, move |this, _, _, cx| {
                        this.settle_code(index, cx)
                    }),
                ]
            })
            .collect();
        let focus = name_input.read(cx).focus_handle.clone();
        self.draft = Some(ThemeDraft {
            opened: (name.clone(), colors),
            id,
            base,
            name,
            name_input,
            colors,
            hex_inputs,
            active: 5,
            hsv: Hsv::from_rgb(colors[5]),
            _settle: settle,
        });
        window.focus(&focus, cx);
        self.preview(cx);
        cx.notify();
    }

    pub(super) fn select_color(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.as_mut().filter(|draft| draft.active != index) {
            draft.active = index;
            draft.hsv = Hsv::from_rgb(draft.colors[index]);
            cx.notify();
        }
    }

    /// A refused or shortened code gives way to the seed's color, written in full.
    fn settle_code(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else {
            return;
        };
        let code = format_hex_color(draft.colors[index]);
        draft.hex_inputs[index].update(cx, |input, cx| {
            if input.content() != code {
                input.set_content(code, cx);
            }
        });
    }

    /// `rewrite` puts the new value in the field, for changes made outside it.
    fn set_color(&mut self, index: usize, color: u32, rewrite: bool, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if rewrite {
            draft.hex_inputs[index].update(cx, |input, cx| {
                input.set_content(format_hex_color(color), cx)
            });
        } else if draft.active == index {
            draft.hsv = Hsv::from_rgb(color);
        }
        if draft.colors[index] != color {
            draft.colors[index] = color;
            self.preview(cx);
        }
        cx.notify();
    }

    pub(super) fn set_hsv(&mut self, hsv: Hsv, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        draft.hsv = hsv;
        let index = draft.active;
        self.set_color(index, hsv.to_rgb(), true, cx);
    }

    pub(super) fn press_picker(
        &mut self,
        part: PickerPart,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.drag = Some(part);
        self.drag_picker(position, cx);
    }

    pub(super) fn drag_picker(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(part), Some(draft)) = (self.drag, &self.draft) else {
            return;
        };
        let hsv = draft.hsv;
        match part {
            PickerPart::Field => {
                if let Some(bounds) = self.field_bounds.get() {
                    self.set_hsv(color_picker::field_value(bounds, position, hsv.h), cx);
                }
            }
            PickerPart::Hue => {
                if let Some(bounds) = self.hue_bounds.get() {
                    self.set_hsv(
                        Hsv {
                            h: color_picker::hue_value(bounds, position),
                            ..hsv
                        },
                        cx,
                    );
                }
            }
        }
    }

    /// Derives the draft's theme off the UI thread, a pale accent taking tens of
    /// milliseconds: a drag in the picker previews the latest colors once the
    /// previous derivation ends, never a queue of stale ones.
    pub(super) fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else { return };
        self.preview_wanted = Some(draft.colors);
        if self.previewing {
            return;
        }
        self.previewing = true;
        cx.spawn(async move |this, cx| loop {
            let Ok(Some((colors, vision))) = this.update(cx, |this, cx| {
                let wanted = this
                    .preview_wanted
                    .take()
                    .zip(this.owner.read_with(cx, |app, _| app.color_vision()).ok());
                // Checked and cleared together: a later preview starts a new loop.
                this.previewing = wanted.is_some();
                wanted
            }) else {
                return;
            };
            let theme = cx
                .background_spawn(async move { OxydeTheme::from_colors(colors, vision) })
                .await;
            let applied = this.update(cx, |this, cx| {
                // A draft closed meanwhile has restored the saved theme.
                if this.draft.is_some() {
                    let _ = this
                        .owner
                        .update(cx, |app, cx| app.preview_theme(theme, cx));
                }
            });
            if applied.is_err() {
                return;
            }
        })
        .detach();
    }

    /// The saved theme becomes the one of its mode, back in the gallery.
    pub(super) fn save_draft(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_ref().filter(|draft| draft.can_save()) else {
            return;
        };
        let (id, base, colors) = (draft.id.clone(), draft.base, draft.colors);
        let name = draft.name.trim().to_string();
        let _ = self.owner.update(cx, |app, cx| {
            let id = id.unwrap_or_else(|| CustomTheme::next_id(app.custom_themes()));
            let name = if name.is_empty() {
                builtin_label(base, cx).to_string()
            } else {
                name
            };
            app.save_custom_theme(CustomTheme::new(id, name, base, colors), cx);
        });
        self.draft = None;
        self.drag = None;
        self.reveal = Some(crate::theme::are_light(colors));
        cx.notify();
    }

    pub(super) fn choose(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        let _ = self
            .owner
            .update(cx, |app, cx| app.choose_theme(choice, cx));
        cx.notify();
    }

    pub(super) fn delete_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        self.draft = None;
        self.drag = None;
        let _ = self
            .owner
            .update(cx, |app, cx| app.delete_custom_theme(id, cx));
        cx.notify();
    }

    /// The window closes: neither its draft nor the other mode's theme stay in view.
    pub(super) fn end_previews(&mut self, cx: &mut Context<Self>) {
        self.draft = None;
        self.drag = None;
        let _ = self.owner.update(cx, |app, cx| app.end_theme_preview(cx));
    }

    pub(super) fn discard_draft(&mut self, cx: &mut Context<Self>) {
        if self.draft.take().is_some() {
            let _ = self.owner.update(cx, |app, cx| app.apply_theme(cx));
        }
        self.drag = None;
        cx.notify();
    }
}

fn new_name(source: SharedString, cx: &App) -> String {
    let mut args = FluentArgs::new();
    args.set("name", source.to_string());
    cx.i18n()
        .text_with_args(Message::ThemeNewName, &args)
        // Without the invisible marks Fluent puts around the name: this one is saved.
        .replace(['\u{2068}', '\u{2069}'], "")
}

/// The name of a copy of the user theme `name`: its first free number, from 2.
fn copy_name(name: &str, custom: &[CustomTheme]) -> String {
    let stem = match name.rsplit_once(' ') {
        Some((stem, number)) if number.parse::<u32>().is_ok() => stem,
        _ => name,
    };
    (2..)
        .map(|number| format!("{stem} {number}"))
        .find(|name| !custom.iter().any(|theme| &theme.name == name))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/draft.rs"]
mod tests;
