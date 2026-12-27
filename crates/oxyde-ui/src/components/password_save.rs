//! How long a password is kept, as GTK's mount dialog offers it: stacked radio sentences, one
//! focus stop for the group.
use crate::i18n::{I18nContext, Message};
use crate::platform::PasswordSave;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

/// The choices of GTK's mount dialog, in its order.
const SAVES: [(PasswordSave, Message); 3] = [
    (PasswordSave::Never, Message::RemoteRememberNever),
    (PasswordSave::Session, Message::RemoteRememberSession),
    (PasswordSave::Permanently, Message::RemoteRememberAlways),
];

/// The choice an arrow key or Space gives, wrapping, while the group has the focus.
pub(crate) fn stepped(save: PasswordSave, key: &str) -> Option<PasswordSave> {
    let step = match key {
        "left" | "up" => SAVES.len() - 1,
        "space" | "right" | "down" => 1,
        _ => return None,
    };
    let index = SAVES
        .iter()
        .position(|(choice, _)| *choice == save)
        .unwrap_or(0);
    Some(SAVES[(index + step) % SAVES.len()].0)
}

/// `choose` receives the clicked choice, once the group has the focus.
pub(crate) fn choices(
    id: &'static str,
    save: PasswordSave,
    focus: &FocusHandle,
    choose: impl Fn(PasswordSave, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let theme = *cx.theme();
    let ring = crate::elements::focus_ring::keyboard_focused(focus, window);
    let choose = Rc::new(choose);
    let mut choices = div().id(id).track_focus(focus).flex().flex_col().min_w_0();
    for (index, (choice, label)) in SAVES.into_iter().enumerate() {
        let (choose, focus) = (choose.clone(), focus.clone());
        choices = choices.child(
            div()
                .id((SharedString::from(format!("{id}-choice")), index))
                .flex()
                .items_center()
                .gap(rems(0.5))
                .py_1()
                .min_w_0()
                // The group is one focus stop: the ring marks its chosen radio.
                .child(crate::elements::focus_ring::focus_ring(
                    crate::elements::radio::radio(theme, save == choice),
                    ring && save == choice,
                    true,
                    theme,
                ))
                .child(div().min_w_0().child(cx.i18n().text(label)))
                .on_click(move |_, window, cx| {
                    window.focus(&focus, cx);
                    choose(choice, cx);
                }),
        );
    }
    choices
}

#[cfg(test)]
#[path = "tests/password_save.rs"]
mod tests;
