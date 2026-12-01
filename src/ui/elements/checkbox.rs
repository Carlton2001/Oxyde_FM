use crate::ui::theme::OxydeTheme;
use gpui::{prelude::*, *};

pub(crate) const CHECKBOX_SIZE: Rems = rems(1.0);

/// Shared visual only; callers retain focus, hit targets and actions.
pub(crate) fn checkbox(theme: OxydeTheme, checked: bool, partial: bool) -> Div {
    let marked = checked || partial;
    div()
        .size(CHECKBOX_SIZE)
        .flex_none()
        .rounded(rems(0.25))
        .border(rems(0.0625))
        .border_color(if marked {
            theme.accent
        } else {
            theme.checkbox_border
        })
        .bg(if marked { theme.accent } else { theme.surface })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |d| {
            d.child(
                svg()
                    .path("icons/check.svg")
                    .size(rems(0.75))
                    .text_color(theme.text_on_accent),
            )
        })
        // Partial reads as a dash on the same fill, like GTK and Windows.
        .when(partial && !checked, |d| {
            d.child(
                div()
                    .w(rems(0.5))
                    .h(rems(0.125))
                    .rounded_full()
                    .bg(theme.text_on_accent),
            )
        })
}
