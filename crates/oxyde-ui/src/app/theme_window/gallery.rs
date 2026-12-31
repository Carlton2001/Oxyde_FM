//! The themes as miniatures, light ones then dark ones: one is in use, or one of each
//! when they follow the system. Choosing one applies it at once, the other mode's as a
//! preview until the window closes.

use super::draft::{builtin_label, theme_name};
use super::miniature::miniature;
use super::ThemeWindow;
use crate::components::tool_window::section;
use crate::elements::color_picker::measure;
use crate::elements::focus_ring;
use crate::i18n::{I18nContext, Message};
use crate::theme::{
    choice_colors, is_light_choice, CustomTheme, OxydeTheme, ThemeChoice, ThemeContext, ThemeId,
    ThemeSelection,
};
use gpui::prelude::*;
use gpui::*;

/// The narrowest a card gets before the gallery drops a column.
const CARD_MIN_WIDTH: f32 = 11.5;
const GAP: f32 = 0.75;
const CARD_RADIUS: Rems = rems(0.5);

/// Cards per row in `width`, both in rems.
pub(super) fn columns(width: f32) -> usize {
    (((width + GAP) / (CARD_MIN_WIDTH + GAP)) as usize).clamp(1, 6)
}

/// The card an arrow, Home or End reaches from `current` among `count`; from none, the first.
pub(super) fn step(
    key: &str,
    current: Option<usize>,
    count: usize,
    columns: usize,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(current) = current else {
        return Some(if key == "end" { last } else { 0 });
    };
    Some(match key {
        "home" => 0,
        "end" => last,
        "left" => current.saturating_sub(1),
        "right" => (current + 1).min(last),
        "up" => current.checked_sub(columns).unwrap_or(current),
        // From above a shorter last row, its last card.
        "down" if current / columns < last / columns => (current + columns).min(last),
        _ => current,
    })
}

/// The light or dark themes, in the gallery's order: the built-in ones, then the user's.
fn of_mode(light: bool, custom: &[CustomTheme]) -> Vec<ThemeChoice> {
    ThemeId::ALL
        .into_iter()
        .map(ThemeChoice::Builtin)
        .chain(
            custom
                .iter()
                .map(|theme| ThemeChoice::Custom(theme.id.clone())),
        )
        .filter(|choice| is_light_choice(choice, custom) == light)
        .collect()
}

/// `ringed` marks the card the keyboard is on.
fn card(
    id: SharedString,
    name: SharedString,
    colors: [u32; 6],
    own: bool,
    selected: bool,
    ringed: bool,
    theme: OxydeTheme,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .min_w_0()
        .p(rems(0.25))
        .flex()
        .flex_col()
        .rounded(CARD_RADIUS)
        .border(rems(0.125))
        .border_color(if selected {
            theme.accent
        } else {
            transparent_black()
        })
        .when(!selected, |card| card.hover(|card| card.bg(theme.hover)))
        .child(miniature(colors, rems(5.0), theme))
        .child(
            div()
                .h(rems(1.75))
                .px(rems(0.125))
                .flex()
                .items_center()
                .gap(rems(0.375))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(selected, |name| name.font_weight(FontWeight::MEDIUM))
                        .child(name),
                )
                // A theme of the user's, which can be edited.
                .when(own, |label| {
                    label.child(
                        svg()
                            .path("icons/pencil.svg")
                            .size(rems(0.75))
                            .flex_none()
                            .text_color(theme.text_muted),
                    )
                })
                .when(selected, |label| {
                    label.child(
                        svg()
                            .path("icons/check.svg")
                            .size(rems(0.875))
                            .flex_none()
                            .text_color(theme.accent),
                    )
                }),
        )
        .when(ringed, |card| {
            // From the padding box, inside the card's border.
            card.child(focus_ring::ring(theme).rounded(focus_ring::around(CARD_RADIUS)))
        })
}

impl ThemeWindow {
    fn stop(&self, light: bool) -> &FocusHandle {
        if light {
            &self.stops.light
        } else {
            &self.stops.dark
        }
    }

    /// The arrows, Home and End in a group of themes choose the one they reach, as a click
    /// does; Enter and Space the first of a group without a choice.
    pub(super) fn step_theme(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(light) = [true, false]
            .into_iter()
            .find(|light| self.stop(*light).is_focused(window))
        else {
            return false;
        };
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        let app = owner.read(cx);
        let choices = of_mode(light, app.custom_themes());
        let current = choices
            .iter()
            .position(|choice| app.theme_selection.selects(choice));
        let Some(next) = step(key, current, choices.len(), self.columns) else {
            return false;
        };
        if current != Some(next) {
            self.choose(choices[next].clone(), cx);
        }
        self.reveal = Some(light);
        cx.notify();
        true
    }

    /// The theme the keyboard is on, and whether it is among the light ones.
    pub(super) fn cursor_theme(&self, window: &Window, cx: &App) -> Option<(bool, ThemeChoice)> {
        let light = [true, false]
            .into_iter()
            .find(|light| self.stop(*light).is_focused(window))?;
        let owner = self.owner.upgrade()?;
        let app = owner.read(cx);
        let mut choices = of_mode(light, app.custom_themes());
        let cursor = choices
            .iter()
            .position(|choice| app.theme_selection.selects(choice))
            .unwrap_or(0);
        Some((light, choices.swap_remove(cursor)))
    }

    /// The heading of a mode's themes; while they follow the system, it names the mode and
    /// marks the system's, solid, and the other one, outlined, during its preview.
    fn render_heading(&self, light: bool, selection: &ThemeSelection, cx: &App) -> Div {
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let follows = selection.follows_system();
        let title = match (follows, light) {
            (true, true) => Message::ThemeLightMode,
            (true, false) => Message::ThemeDarkMode,
            (false, true) => Message::ThemeLightSection,
            (false, false) => Message::ThemeDarkSection,
        };
        let current = selection.system_dark() == Some(!light);
        let marked = follows && (current || selection.previews_other_mode());
        let icon = if light {
            "icons/sun.svg"
        } else {
            "icons/moon.svg"
        };
        div()
            .h(rems(1.5))
            .flex()
            .items_center()
            .gap(rems(0.5))
            .child(section(i18n.text(title), Some(icon), cx))
            .when(marked, |heading| {
                heading.child(
                    div()
                        .px(rems(0.4375))
                        .rounded_full()
                        .border(rems(0.0625))
                        .border_color(theme.accent)
                        .when(current, |mark| {
                            mark.bg(theme.accent).text_color(theme.text_on_accent)
                        })
                        .text_size(rems(0.6875))
                        .font_weight(FontWeight::MEDIUM)
                        .child(i18n.text(if current {
                            Message::ThemeCurrentMode
                        } else {
                            Message::ThemePreview
                        })),
                )
            })
    }

    fn render_mode(
        &self,
        light: bool,
        custom: &[CustomTheme],
        selection: &ThemeSelection,
        reveal: Option<ScrollHandle>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *cx.theme();
        let stop = self.stop(light);
        let keyboard = focus_ring::keyboard_focused(stop, window);
        let choices = of_mode(light, custom);
        // Without a choice in the group, the keyboard waits on its first card.
        let cursor = choices
            .iter()
            .position(|choice| selection.selects(choice))
            .unwrap_or(0);
        let menu = self.menu.as_ref().map(|menu| menu.choice.clone());
        let cards = choices
            .into_iter()
            .enumerate()
            .map(|(index, choice)| {
                let (id, name) = match &choice {
                    ThemeChoice::Builtin(id) => (id.as_str(), builtin_label(*id, cx)),
                    ThemeChoice::Custom(id) => (id.as_str(), theme_name(&choice, custom, cx)),
                };
                let own = matches!(choice, ThemeChoice::Custom(_));
                card(
                    format!("theme-card-{own}-{id}").into(),
                    name,
                    choice_colors(&choice, custom),
                    own,
                    selection.selects(&choice),
                    keyboard && index == cursor,
                    theme,
                )
                .when_some(
                    reveal.clone().filter(|_| index == cursor),
                    |card, scroll| {
                        card.child(crate::components::popup::keyboard::reveal_when_drawn(
                            scroll,
                        ))
                    },
                )
                .when(index == cursor, |card| {
                    let bounds = self.cursor_bounds[usize::from(light)].clone();
                    card.child(measure(bounds))
                })
                // Its menu may cover the pointer's hover.
                .when(menu.as_ref() == Some(&choice), |card| card.bg(theme.hover))
                .on_mouse_down(MouseButton::Right, {
                    let choice = choice.clone();
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.open_menu(choice.clone(), event.position, cx)
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.choose(choice.clone(), cx)),
                )
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap(rems(0.375))
            .child(self.render_heading(light, selection, cx))
            .child(
                div()
                    .id(if light { "themes-light" } else { "themes-dark" })
                    .track_focus(stop)
                    .grid()
                    .grid_cols(self.columns as u16)
                    .gap(rems(GAP))
                    .children(cards),
            )
    }

    pub(super) fn render_gallery(
        &mut self,
        custom: &[CustomTheme],
        selection: &ThemeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let reveal = self.reveal.take().map(|light| {
            let scroll = crate::components::scroll_area::handle("theme-gallery-state", window, cx);
            (light, scroll)
        });
        let of = |light: bool| {
            reveal
                .as_ref()
                .filter(|(mode, _)| *mode == light)
                .map(|(_, scroll)| scroll.clone())
        };
        div()
            .flex()
            .flex_col()
            .gap(rems(1.0))
            .child(self.render_mode(true, custom, selection, of(true), window, cx))
            .child(self.render_mode(false, custom, selection, of(false), window, cx))
    }
}

#[cfg(test)]
#[path = "tests/gallery.rs"]
mod tests;
