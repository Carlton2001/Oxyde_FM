//! The footer buttons and keyboard of modal prompts: one look, a focus ring only when
//! the keyboard brought the focus, a press on release as GTK does, or on Enter and Space
//! while the button has the keyboard. The calling dialog keeps its state, its order of
//! focus stops and what Escape and Enter mean elsewhere. One press, one answer: a key held or
//! the second click of a double-click would answer the prompt that follows, unseen.
use crate::elements::button::{action, button_style, ButtonVariant};
use crate::elements::focus_ring::{focus_ring, keyboard_focused};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct DialogButton {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    focus: Option<FocusHandle>,
    enabled: bool,
    icon: Option<&'static str>,
    on_press: Option<Press>,
}

/// A footer action: `Secondary` for Cancel and neutral choices, `Primary` for the
/// action asked for, `Danger` when it destroys.
pub(crate) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
) -> DialogButton {
    DialogButton {
        id: id.into(),
        label: label.into(),
        variant,
        focus: None,
        enabled: true,
        icon: None,
        on_press: None,
    }
}

impl DialogButton {
    /// A focus stop of the dialog's Tab order.
    pub(crate) fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// A disabled button keeps its place and its focus stop, and does nothing.
    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// An icon before the label, in the label's color.
    pub(crate) fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    pub(crate) fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(press));
        self
    }

    pub(crate) fn focus_handle(&self) -> Option<&FocusHandle> {
        self.focus.as_ref()
    }
}

impl RenderOnce for DialogButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *cx.theme();
        let ring = self
            .focus
            .as_ref()
            .is_some_and(|focus| keyboard_focused(focus, window));
        let press = self.on_press.filter(|_| self.enabled);
        let key_press = press.clone();
        // The ring says where the keyboard is: the border keeps its resting color.
        let border = match self.variant {
            ButtonVariant::Secondary => theme.border,
            ButtonVariant::Primary | ButtonVariant::Danger => transparent_black(),
        };
        let button = action(button_style(
            div().id(self.id),
            theme,
            self.variant,
            self.enabled,
        ))
        .focus_visible(move |style| style.border_color(border))
        .when_some(self.focus, |button, focus| {
            button
                .track_focus(&focus)
                .on_key_down(move |event, window, cx| {
                    if let Some(presses) = accepts_key(event) {
                        if let Some(press) = key_press.as_ref().filter(|_| presses) {
                            press(window, cx);
                        }
                        cx.stop_propagation();
                    }
                })
        })
        // Keys are handled above, on press, as the dialogs' other controls.
        .when_some(press, |button, press| {
            button.on_click(move |event, window, cx| {
                if accepts_click(event.is_keyboard(), event.click_count()) {
                    press(window, cx);
                }
            })
        })
        .when_some(self.icon, |button, path| {
            let color = match self.variant {
                ButtonVariant::Secondary => theme.text,
                ButtonVariant::Primary => theme.text_on_accent,
                ButtonVariant::Danger => theme.text_on_danger,
            };
            button.child(
                svg()
                    .path(path)
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(color),
            )
        })
        .child(self.label);
        focus_ring(button, ring, false, theme)
    }
}

/// Whether a key of the button presses it: not one held since another prompt. None for the
/// other keys.
fn accepts_key(event: &KeyDownEvent) -> Option<bool> {
    let keystroke = &event.keystroke;
    let takes = matches!(keystroke.key.as_str(), "enter" | "space");
    (takes && !keystroke.modifiers.modified()).then_some(!event.is_held)
}

/// Whether a click presses a button that may close one prompt and show the next under the
/// pointer: not the second one of a double-click, nor the click a key makes, handled as a key.
pub(crate) fn accepts_click(keyboard: bool, click_count: usize) -> bool {
    !keyboard && click_count <= 1
}

/// Moves the keyboard to the next stop of `order`, or the previous one with Shift.
pub(crate) fn cycle(order: &[FocusHandle], backwards: bool, window: &mut Window, cx: &mut App) {
    let current = order
        .iter()
        .position(|focus| focus.contains_focused(window, cx));
    if let Some(next) = next_stop(current, order.len(), backwards) {
        window.focus(&order[next], cx);
    }
}

/// Left and Up move the keyboard to the previous button of a footer, Right and Down to the
/// next, as in Windows and GTK prompts, while one of `buttons` holds it. Returns whether
/// the key was taken.
pub(crate) fn step_buttons(
    buttons: &[FocusHandle],
    keystroke: &Keystroke,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let backwards = match keystroke.key.as_str() {
        "left" | "up" => true,
        "right" | "down" => false,
        _ => return false,
    };
    if keystroke.modifiers.modified() || !buttons.iter().any(|focus| focus.is_focused(window)) {
        return false;
    }
    cycle(buttons, backwards, window, cx);
    true
}

/// A footer whose `buttons`, in order, the arrows go through ([`step_buttons`]).
pub(crate) fn button_row(footer: Div, buttons: Vec<FocusHandle>) -> Div {
    footer.on_key_down(move |event, window, cx| {
        if step_buttons(&buttons, &event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    })
}

/// From outside the order, Tab starts at its first stop and Shift+Tab at its last.
fn next_stop(current: Option<usize>, count: usize, backwards: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match current {
        Some(index) if backwards => (index + count - 1) % count,
        Some(index) => (index + 1) % count,
        None if backwards => count - 1,
        None => 0,
    })
}

#[cfg(test)]
#[path = "dialog/tests/cycle.rs"]
mod tests;

#[cfg(test)]
#[path = "dialog/tests/press.rs"]
mod press_tests;
