//! Window frame: the settings of every theme above the gallery, or the editor, and their
//! actions in the footer.

use super::draft::theme_name;
use super::gallery;
use super::{ThemeWindow, ICON};
use crate::components::dialog::{self, DialogButton};
use crate::components::tool_window::{footer, header, pointer_drag};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::button::ButtonVariant;
use crate::elements::focus_ring::{focus_ring, keyboard_focused};
use crate::elements::segmented::{segment, segmented, SegmentPlace};
use crate::elements::toggle::toggle;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::shortcuts::Command;
use crate::theme::{ColorVision, OxydeTheme, ThemeChoice, ThemeContext, ThemeSelection};
use gpui::prelude::*;
use gpui::*;

type Action = fn(&mut ThemeWindow, &mut Window, &mut Context<ThemeWindow>);

/// Side margin of the window's content.
const MARGIN: f32 = 1.25;
/// Room kept for the gallery's scrollbar.
const SCROLLBAR: f32 = 1.0;
/// Characters of a theme's name shown in the footer's action.
const NAME_LIMIT: usize = 28;
/// Opacity of a setting that cannot be changed; its hint, which tells why, stays readable.
const DISABLED: f32 = 0.5;

/// A setting of every theme: its icon, its name with a hint, and its control.
fn setting(
    id: &'static str,
    icon: &'static str,
    label: AnyElement,
    hint: Option<SharedString>,
    enabled: bool,
    theme: OxydeTheme,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(crate::style::MENU_ITEM_HEIGHT)
        .px(rems(0.5))
        .flex()
        .items_center()
        .gap(rems(0.625))
        .rounded(rems(0.3125))
        .child(
            svg()
                .path(icon)
                .size(rems(1.0))
                .flex_none()
                .text_color(theme.text)
                .when(!enabled, |icon| icon.opacity(DISABLED)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .when(hint.is_some(), |column| column.py(rems(0.375)))
                .child(
                    div()
                        .when(!enabled, |label| label.opacity(DISABLED))
                        .child(label),
                )
                .when_some(hint, |column, hint| {
                    column.child(
                        div()
                            .text_size(rems(0.75))
                            .text_color(theme.text_muted)
                            .child(hint),
                    )
                }),
        )
}

impl ThemeWindow {
    /// A disabled button keeps its place and its focus stop, and does nothing.
    fn button(
        &self,
        id: &'static str,
        label: SharedString,
        variant: ButtonVariant,
        enabled: bool,
        focus: &FocusHandle,
        action: Action,
        cx: &mut Context<Self>,
    ) -> DialogButton {
        let handle = cx.entity().downgrade();
        dialog::button(id, label, variant)
            .focus(focus)
            .enabled(enabled)
            .on_press(move |window, cx| {
                let _ = handle.update(cx, |this, cx| action(this, window, cx));
            })
    }

    /// Tab goes through the window as it reads: the settings, the light then the dark
    /// themes and the footer, or the editor's fields and picker, then its actions.
    fn tab_order(&self, cx: &App) -> Vec<FocusHandle> {
        let stops = &self.stops;
        let Some(draft) = &self.draft else {
            return [
                &stops.follow,
                &stops.vision,
                &stops.light,
                &stops.dark,
                &stops.edit,
                &stops.close,
            ]
            .map(FocusHandle::clone)
            .to_vec();
        };
        let mut order = vec![draft.name_input.read(cx).focus_handle.clone()];
        order.extend(
            draft
                .hex_inputs
                .iter()
                .map(|input| input.read(cx).focus_handle.clone()),
        );
        order.extend([stops.field.clone(), stops.hue.clone()]);
        if draft.id.is_some() {
            order.push(stops.delete.clone());
        }
        order.extend([stops.cancel.clone(), stops.save.clone()]);
        order
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |app, cx| {
            if app.theme_selection.can_follow_system() {
                app.set_theme_follows_system(!app.theme_selection.follows_system(), cx)
            }
        });
        cx.notify();
    }

    /// Left and Right on the color vision choices take the previous or next one.
    fn step_color_vision(&mut self, forward: bool, cx: &mut Context<Self>) {
        const ORDER: [ColorVision; 3] = [
            ColorVision::Typical,
            ColorVision::RedGreen,
            ColorVision::BlueYellow,
        ];
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let current = owner.read(cx).color_vision();
        let index = ORDER.iter().position(|v| *v == current).unwrap_or(0);
        let next = ORDER[(index + if forward { 1 } else { ORDER.len() - 1 }) % ORDER.len()];
        owner.update(cx, |app, cx| app.set_color_vision(next, cx));
        cx.notify();
    }

    fn cycle(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.tab_order(cx);
        dialog::cycle(&order, backwards, window, cx);
        cx.notify();
    }

    /// The choices that apply whatever the theme.
    fn render_settings(
        &self,
        selection: &ThemeSelection,
        vision: ColorVision,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let follows = selection.follows_system();
        let available = selection.can_follow_system();
        let hint = match (follows, selection.system_dark()) {
            (_, None) => Message::ThemeSystemUnknown,
            (false, _) => Message::ThemeFollowSystemHint,
            (true, Some(true)) if selection.previews_other_mode() => Message::ThemePreviewLight,
            (true, Some(false)) if selection.previews_other_mode() => Message::ThemePreviewDark,
            (true, Some(false)) => Message::ThemeSystemLight,
            (true, Some(true)) => Message::ThemeSystemDark,
        };
        let follow = setting(
            "theme-follow-system",
            "icons/monitor.svg",
            div()
                .child(i18n.text(Message::ThemeFollowSystem))
                .into_any_element(),
            Some(i18n.text(hint)),
            available,
            theme,
        )
        .track_focus(&self.stops.follow)
        .when(available, |row| row.hover(|row| row.bg(theme.hover)))
        .child(focus_ring(
            div()
                .when(!available, |switch| switch.opacity(DISABLED))
                .child(toggle("theme-follow-switch", follows, theme)),
            keyboard_focused(&self.stops.follow, window),
            false,
            theme,
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.toggle_follow(cx)),
        );
        // First line as the title, one line per mode below it.
        let text = i18n.text(Message::ThemeColorVisionDescription);
        let (title, modes) = text.split_once('\n').unwrap_or((&text, ""));
        let tooltip = Tooltip::with_meta(title.to_string(), modes.to_string());
        let label = div()
            .id("theme-color-vision-label")
            .flex()
            .items_center()
            .gap(rems(0.375))
            .child(i18n.text(Message::ThemeColorVision))
            .child(
                svg()
                    .path("icons/info.svg")
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(theme.text_muted),
            )
            .fixed_tooltip(tooltip);
        // As wide as its text, so the tooltip opens under it.
        let label = div().flex().child(label).into_any_element();
        let vision = setting(
            "theme-color-vision-row",
            "icons/eye.svg",
            label,
            None,
            true,
            theme,
        )
        .child(self.render_color_vision(vision, window, cx));
        div()
            .flex_none()
            .px(rems(MARGIN - 0.5))
            .py(rems(0.5))
            .flex()
            .flex_col()
            .gap(rems(0.125))
            .bg(theme.sidebar)
            .border_b(rems(0.0625))
            .border_color(theme.border)
            .child(follow)
            .child(vision)
    }

    fn render_color_vision(
        &self,
        current: ColorVision,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = *cx.theme();
        let keyboard = keyboard_focused(&self.stops.vision, window);
        let mut group = segmented(
            "theme-color-vision",
            keyboard.then_some(theme.accent),
            theme,
        )
        .track_focus(&self.stops.vision);
        for (index, (vision, message)) in [
            (ColorVision::Typical, Message::ColorVisionTypical),
            (ColorVision::RedGreen, Message::ColorVisionRedGreen),
            (ColorVision::BlueYellow, Message::ColorVisionBlueYellow),
        ]
        .into_iter()
        .enumerate()
        {
            let owner = self.owner.clone();
            group = group.child(
                segment(
                    SharedString::from(format!("color-vision-{}", vision.as_str())),
                    current == vision,
                    true,
                    theme,
                )
                .place(index, 3)
                .child(cx.i18n().text(message))
                .on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |app, cx| app.set_color_vision(vision, cx));
                }),
            );
        }
        group
    }

    /// Creates a theme from the one chosen, or edits it when it is the user's.
    fn render_gallery_footer(
        &self,
        target: &ThemeChoice,
        name: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let message = match target {
            ThemeChoice::Builtin(_) => Message::ThemeCreate,
            ThemeChoice::Custom(_) => Message::ThemeEdit,
        };
        let icon = match target {
            ThemeChoice::Builtin(_) => "icons/plus.svg",
            ThemeChoice::Custom(_) => "icons/pencil.svg",
        };
        let name = name.replace(['\u{2068}', '\u{2069}'], "");
        let mut shown: String = name.chars().take(NAME_LIMIT).collect();
        if shown.len() < name.len() {
            shown.push('…');
        }
        let mut args = FluentArgs::new();
        args.set("name", shown);
        let label = cx.i18n().text_with_args(message, &args);
        let close = cx.i18n().text(Message::Close);
        dialog::button_row(
            footer(cx),
            vec![self.stops.edit.clone(), self.stops.close.clone()],
        )
        .child(
            self.button(
                "theme-edit",
                label,
                ButtonVariant::Secondary,
                true,
                &self.stops.edit,
                |this, window, cx| {
                    if let Some(owner) = this.owner.upgrade() {
                        let choice = owner.read(cx).theme_selection.in_view().clone();
                        this.start_draft(choice, false, window, cx);
                    }
                },
                cx,
            )
            .icon(icon),
        )
        .child(div().flex_1())
        .child(self.button(
            "theme-close",
            close,
            ButtonVariant::Secondary,
            true,
            &self.stops.close,
            |this, window, cx| this.close(window, cx),
            cx,
        ))
    }

    /// Delete stands apart from Cancel and Save.
    fn render_editor_footer(&self, own: bool, can_save: bool, cx: &mut Context<Self>) -> Div {
        let text = |message| cx.i18n().text(message);
        let (delete, cancel, save) = (
            text(Message::ThemeDelete),
            text(Message::Cancel),
            text(Message::ThemeSave),
        );
        // The arrows go from one action to the next.
        let buttons = own
            .then(|| self.stops.delete.clone())
            .into_iter()
            .chain([self.stops.cancel.clone(), self.stops.save.clone()])
            .collect();
        dialog::button_row(footer(cx), buttons)
            .when(own, |row| {
                row.child(
                    self.button(
                        "theme-delete",
                        delete,
                        ButtonVariant::Secondary,
                        true,
                        &self.stops.delete,
                        |this, window, cx| {
                            let draft = this.draft.as_ref();
                            let theme = draft.and_then(|d| Some((d.id.clone()?, d.name.clone())));
                            if let Some((id, name)) = theme {
                                this.ask_delete(id, name, window, cx);
                            }
                        },
                        cx,
                    )
                    .icon("icons/trash.svg"),
                )
            })
            .child(div().flex_1())
            .child(self.button(
                "theme-cancel",
                cancel,
                ButtonVariant::Secondary,
                true,
                &self.stops.cancel,
                |this, _, cx| this.discard_draft(cx),
                cx,
            ))
            .child(self.button(
                "theme-save",
                save,
                ButtonVariant::Primary,
                can_save,
                &self.stops.save,
                |this, _, cx| this.save_draft(cx),
                cx,
            ))
    }
}

impl Render for ThemeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let title = cx.i18n().text(Message::ThemeWindowTitle);
        window.set_window_title(title.as_ref());
        let Some(owner) = self.owner.upgrade() else {
            return div().into_any_element();
        };
        let app = owner.read(cx);
        window.set_rem_size(px(app.ui_rem_size() as f32));
        let selection = app.theme_selection.clone();
        let vision = app.color_vision();
        let custom = app.custom_themes().to_vec();
        // The gallery and the editor take their focus stops with them; keep Escape working.
        let stops = &self.stops;
        let left_behind = if self.draft.is_none() {
            vec![
                &stops.field,
                &stops.hue,
                &stops.delete,
                &stops.cancel,
                &stops.save,
            ]
        } else {
            vec![
                &stops.follow,
                &stops.vision,
                &stops.light,
                &stops.dark,
                &stops.edit,
                &stops.close,
            ]
        }
        .iter()
        .any(|stop| stop.is_focused(window));
        if self.prompt.is_some() {
            if !self.stops.prompt_cancel.is_focused(window)
                && !self.stops.prompt_confirm.is_focused(window)
            {
                window.focus(&self.stops.prompt_cancel, cx);
            }
        } else if left_behind || window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let width = crate::components::client_decorations::content_bounds(window)
            .size
            .width
            / window.rem_size();
        let width = width - 2.0 * MARGIN - SCROLLBAR;
        self.columns = gallery::columns(width);
        let editing = self
            .draft
            .as_ref()
            .map(|draft| (draft.id.is_some(), draft.can_save()));
        // One scroll position each: the editor opens at its top.
        let (scroll, content) = if editing.is_some() {
            ("theme-editor-state", self.render_editor(width, window, cx))
        } else {
            (
                "theme-gallery-state",
                self.render_gallery(&custom, &selection, window, cx),
            )
        };
        let content = crate::components::scroll_area::scroll_area(
            scroll,
            div().flex_1().min_h_0().w_full(),
            div()
                .id("theme-content-scroll")
                .size_full()
                .px(rems(MARGIN))
                .py(rems(0.875))
                .child(content),
            false,
            window,
            cx,
        );
        let settings = editing
            .is_none()
            .then(|| self.render_settings(&selection, vision, window, cx));
        let actions = match editing {
            Some((own, can_save)) => self.render_editor_footer(own, can_save, cx),
            None => {
                let target = selection.in_view().clone();
                let name = theme_name(&target, &custom, cx);
                self.render_gallery_footer(&target, name, cx)
            }
        };
        let close = cx.entity().downgrade();
        let keys = cx.entity().downgrade();
        let frame = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.active_background)
            .text_color(theme.text)
            .font_family("Inter")
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .text_size(rems(0.8125))
            .line_height(relative(1.25))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if this.menu.is_some() {
                    return;
                }
                if event.keystroke.key == "tab"
                    && !(modifiers.control || modifiers.alt || modifiers.platform)
                {
                    match this.prompt_order() {
                        Some(order) => {
                            dialog::cycle(&order, modifiers.shift, window, cx);
                            cx.notify();
                        }
                        None => this.cycle(modifiers.shift, window, cx),
                    }
                    cx.stop_propagation();
                }
            }))
            .on_key_down(move |event, window, cx| {
                let key = event.keystroke.key.as_str();
                if Command::find(&event.keystroke) == Some(Command::ContextMenu) {
                    let opened = keys.update(cx, |this, cx| this.open_keyboard_menu(window, cx));
                    if opened.unwrap_or(false) {
                        cx.stop_propagation();
                    }
                    return;
                }
                if !event.keystroke.modifiers.modified()
                    && matches!(
                        key,
                        "up" | "down" | "left" | "right" | "home" | "end" | "enter" | "space"
                    )
                {
                    let taken = keys
                        .update(cx, |this, cx| {
                            if this.stops.follow.is_focused(window) {
                                let presses = matches!(key, "enter" | "space");
                                if presses && !event.is_held {
                                    this.toggle_follow(cx);
                                }
                                presses
                            } else if this.stops.vision.is_focused(window) {
                                let steps = matches!(key, "left" | "right");
                                if steps {
                                    this.step_color_vision(key == "right", cx);
                                }
                                steps
                            } else {
                                this.step_theme(key, window, cx)
                            }
                        })
                        .unwrap_or(false);
                    if taken {
                        cx.stop_propagation();
                    }
                    return;
                }
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    // One press, one step: the menu, the prompt, the draft, then the window.
                    if event.is_held {
                        return;
                    }
                    let _ = keys.update(cx, |this, cx| {
                        if this.menu.is_some() {
                            this.close_menu(cx)
                        } else if this.prompt.is_some() {
                            this.answer_prompt(false, window, cx)
                        } else if this.draft.is_some() {
                            this.leave_draft(window, cx)
                        } else {
                            this.close(window, cx)
                        }
                    });
                }
            })
            .child(header(ICON, title, window, false, cx, move |window, cx| {
                let _ = close.update(cx, |this, cx| this.close(window, cx));
            }))
            .children(settings)
            .child(content)
            .child(actions)
            .children(self.render_menu(window, cx))
            .when_some(self.render_prompt(window, cx), |frame, prompt| {
                frame.child(prompt)
            })
            .when(self.drag.is_some(), |frame| {
                frame.child(pointer_drag(
                    cx.entity(),
                    |this: &mut ThemeWindow, event: &MouseMoveEvent, cx| {
                        this.drag_picker(event.position, cx)
                    },
                    |this: &mut ThemeWindow, cx| {
                        this.drag = None;
                        cx.notify();
                    },
                ))
            });
        crate::components::client_decorations::frame(frame, theme.border, window, cx)
            .into_any_element()
    }
}
