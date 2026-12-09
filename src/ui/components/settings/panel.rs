//! The pane's content: one scrolling column of settings, then a save or integration error.
use super::{columns, controls::separator, unfolded};
use crate::ui::app::OxydeApp;
use crate::ui::elements::button::{action, button_style, ButtonVariant};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;

/// Margin around the column, in rems: with the rows' own 0.375 rem, the controls end
/// as far from the scrollbar's rail as the icons start from the pane's left edge.
pub(super) const PADDING: f32 = 0.5;

/// A failure, in the rows' margins, with Retry when saving failed.
fn error_row(
    error: Message,
    handle: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &App,
) -> impl IntoElement {
    div()
        .px(rems(0.375))
        .py(rems(0.5))
        .flex()
        .items_center()
        .gap(rems(0.75))
        .text_color(theme.error)
        .child(div().flex_1().min_w_0().child(cx.i18n().text(error)))
        .when(error == Message::SettingsSaveError, |row| {
            row.child(
                action(button_style(
                    div().id("settings-retry-save"),
                    theme,
                    ButtonVariant::Secondary,
                    true,
                ))
                .child(cx.i18n().text(Message::Retry))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    handle.update(cx, |view, cx| view.save_preferences(cx));
                }),
            )
        })
}

pub(super) fn render(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> Div {
    let theme = *cx.theme();
    let mut unfolded = view.settings_picker.map(|kind| {
        (
            kind,
            unfolded::choices(view, handle.clone(), kind, window, cx),
        )
    });
    let body = div()
        .flex()
        .flex_col()
        .p(rems(PADDING))
        .child(columns::display_groups(
            view,
            handle.clone(),
            &mut unfolded,
            cx,
        ))
        .child(separator(theme))
        .child(columns::working_groups(
            view,
            handle.clone(),
            &mut unfolded,
            cx,
        ))
        .when_some(view.settings_error, |body, error| {
            body.child(error_row(error, handle.clone(), theme, cx))
        });
    div()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .text_size(rems(0.8125))
        .child(crate::ui::components::scroll_area::scroll_area(
            "settings-pane-scroll-state",
            div().flex_1().min_h_0(),
            div().id("settings-pane-scroll").child(body),
            false,
            window,
            cx,
        ))
}
