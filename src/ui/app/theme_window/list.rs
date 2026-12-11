//! Built-in and user themes; choosing one applies it at once.

use super::draft::builtin_label;
use super::ThemeWindow;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::{
    is_light_background, CustomTheme, OxydeTheme, ThemeChoice, ThemeContext, ThemeId, ThemeSeed,
};
use gpui::prelude::*;
use gpui::*;

fn heading(label: SharedString, theme: OxydeTheme) -> Div {
    div()
        .px(rems(0.75))
        .pt(rems(1.0))
        .pb(rems(0.25))
        .text_size(rems(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .child(label.to_uppercase())
}

/// The six seeds in a row, so themes compare at a glance.
pub(super) fn swatches(colors: [u32; 6], theme: OxydeTheme) -> Div {
    // Corners on the end squares: a clipping parent let them paint past the scrolled list.
    let radius = rems(0.125);
    div()
        .flex()
        .flex_none()
        .rounded(rems(0.1875))
        .border(rems(0.0625))
        .border_color(theme.border)
        .children(colors.into_iter().enumerate().map(move |(index, color)| {
            div()
                .size(rems(0.625))
                .bg(rgb(color))
                .when(index == 0, |square| square.rounded_l(radius))
                .when(index == 5, |square| square.rounded_r(radius))
        }))
}

/// `outlined` marks the selected row while the keyboard holds the list.
fn row(
    id: impl Into<ElementId>,
    label: SharedString,
    colors: [u32; 6],
    selected: bool,
    outlined: bool,
    theme: OxydeTheme,
) -> Stateful<Div> {
    let light = is_light_background(rgb(colors[0]).into());
    div()
        .id(id)
        .h(rems(2.25))
        .flex_none()
        .px(rems(0.75))
        .flex()
        .items_center()
        .gap(rems(0.625))
        .rounded_md()
        .border(rems(0.0625))
        .border_color(if selected && outlined {
            theme.accent
        } else {
            transparent_black()
        })
        .when(selected, |row| row.bg(theme.selected))
        .hover(|row| row.bg(theme.menu_hover))
        .child(
            svg()
                .path(if light {
                    "icons/sun.svg"
                } else {
                    "icons/moon.svg"
                })
                .size(rems(0.875))
                .flex_none()
                .text_color(theme.text),
        )
        .child(div().flex_1().min_w_0().truncate().child(label))
        .child(swatches(colors, theme))
}

impl ThemeWindow {
    /// The themes in the list's order: the built-in ones, then the user's.
    fn choices(&self, cx: &App) -> Vec<ThemeChoice> {
        let custom = self
            .owner
            .upgrade()
            .map(|owner| owner.read(cx).custom_themes().to_vec())
            .unwrap_or_default();
        ThemeId::ALL
            .into_iter()
            .map(ThemeChoice::Builtin)
            .chain(
                custom
                    .into_iter()
                    .map(|saved| ThemeChoice::Custom(saved.id)),
            )
            .collect()
    }

    /// Up, Down, Home and End on the list choose the theme they reach, as a click does.
    pub(super) fn step_theme(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let choices = self.choices(cx);
        let Some(current) = self
            .owner
            .upgrade()
            .map(|owner| owner.read(cx).theme_choice.clone())
        else {
            return false;
        };
        let index = choices.iter().position(|choice| *choice == current);
        let last = choices.len().saturating_sub(1);
        let next = match (key, index) {
            ("home", _) | ("down", None) => 0,
            ("end", _) | ("up", None) => last,
            ("up", Some(index)) => index.saturating_sub(1),
            ("down", Some(index)) => (index + 1).min(last),
            _ => return false,
        };
        if index != Some(next) {
            if let Some(choice) = choices.get(next) {
                self.choose(choice.clone(), window, cx);
            }
        }
        self.reveal_choice = true;
        cx.notify();
        true
    }

    pub(super) fn render_list(
        &self,
        custom: &[CustomTheme],
        choice: &ThemeChoice,
        reveal: Option<ScrollHandle>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // The chosen row, scrolled into view after the keyboard chose it.
        let reveal = move |row: Stateful<Div>, selected: bool| {
            row.when_some(reveal.clone().filter(|_| selected), |row, scroll| {
                row.relative()
                    .child(crate::ui::components::popup::keyboard::reveal_when_drawn(
                        scroll,
                    ))
            })
        };
        let theme = *cx.theme();
        let keyboard = crate::ui::elements::focus_ring::keyboard_focused(&self.stops.list, window);
        let handle = cx.entity().downgrade();
        let choose = move |choice: ThemeChoice| {
            let handle = handle.clone();
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let choice = choice.clone();
                let _ = handle.update(cx, |this, cx| this.choose(choice, window, cx));
            }
        };
        let builtin = ThemeId::ALL
            .into_iter()
            .map(|id| {
                let selected = *choice == ThemeChoice::Builtin(id);
                reveal(
                    row(
                        SharedString::from(format!("theme-{}", id.as_str())),
                        builtin_label(id, cx),
                        ThemeSeed::for_id(id).colors(),
                        selected,
                        keyboard,
                        theme,
                    ),
                    selected,
                )
                .on_mouse_down(MouseButton::Left, choose(ThemeChoice::Builtin(id)))
            })
            .collect::<Vec<_>>();
        let users = custom
            .iter()
            .map(|saved| {
                let current = ThemeChoice::Custom(saved.id.clone());
                let colors = saved.colors(ThemeSeed::for_id(saved.base()).colors());
                let selected = *choice == current;
                reveal(
                    row(
                        SharedString::from(format!("custom-{}", saved.id)),
                        saved.name.clone().into(),
                        colors,
                        selected,
                        keyboard,
                        theme,
                    ),
                    selected,
                )
                .on_mouse_down(MouseButton::Left, choose(current))
            })
            .collect::<Vec<_>>();
        div()
            .id("theme-list")
            .track_focus(&self.stops.list)
            .flex()
            .flex_col()
            .gap(rems(0.1875))
            .child(heading(cx.i18n().text(Message::ThemeBuiltin), theme))
            .children(builtin)
            .child(heading(cx.i18n().text(Message::ThemeCustom), theme))
            .when(users.is_empty(), |list| {
                list.child(
                    div()
                        .px(rems(0.75))
                        .py(rems(0.25))
                        .text_color(theme.text_muted)
                        .child(cx.i18n().text(Message::ThemeCustomEmpty)),
                )
            })
            .children(users)
    }
}
