//! Keyboard focus ring drawn around a checkbox, radio or switch.

use crate::ui::theme::OxydeTheme;
use gpui::{prelude::*, *};

/// Gap between the control's edge and the ring.
const OFFSET: f32 = 0.125;
const WIDTH: f32 = 0.125;

/// Whether `handle` holds focus that the keyboard brought, the only focus the ring shows.
pub(crate) fn keyboard_focused(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.last_input_was_keyboard()
}

/// Surrounds `control` with an accent ring when `visible`, without moving it:
/// the ring overflows the control's box. `round` follows a circular or pill control,
/// otherwise the ring follows the checkbox's corners.
pub(crate) fn focus_ring(
    control: impl IntoElement,
    visible: bool,
    round: bool,
    theme: OxydeTheme,
) -> Div {
    div()
        .relative()
        .flex_none()
        .flex()
        .child(control)
        .when(visible, |wrapper| {
            wrapper.child(
                ring(theme)
                    .when(round, |ring| ring.rounded_full())
                    .when(!round, |ring| ring.rounded(around(rems(0.25)))),
            )
        })
}

/// The ring alone, for a `relative` control that draws it as its last child;
/// the caller rounds it, with [`around`] for a control with square corners.
pub(crate) fn ring(theme: OxydeTheme) -> Div {
    let reach = rems(-(OFFSET + WIDTH));
    div()
        .absolute()
        .top(reach)
        .left(reach)
        .right(reach)
        .bottom(reach)
        .border(rems(WIDTH))
        .border_color(theme.accent)
}

/// Radius of the ring around a control rounded by `radius`, so both curves stay parallel.
pub(crate) fn around(radius: Rems) -> Rems {
    rems(radius.0 + OFFSET + WIDTH)
}

/// The ring as shadows, for a control whose focus GPUI tracks (`tab_index`) and that
/// cannot draw a child for it: the accent ring, then a gap in `gap`, the surface the
/// control stands on, so it reads as [`ring`] does.
pub(crate) fn shadows(theme: &OxydeTheme, gap: Hsla) -> Vec<BoxShadow> {
    let shadow = |color, spread: f32| BoxShadow {
        color,
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: crate::ui::scale::rem_pixels(rems(spread)),
        inset: false,
    };
    vec![shadow(theme.accent, OFFSET + WIDTH), shadow(gap, OFFSET)]
}
