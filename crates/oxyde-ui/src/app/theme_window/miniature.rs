//! Oxyde drawn small in a theme's six seed colors.

use crate::elements::segmented::outline;
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;

/// Widths of the file names, uneven as real ones.
const NAMES: [f32; 5] = [0.62, 0.45, 0.7, 0.38, 0.55];
/// The file drawn selected.
const SELECTED: usize = 1;

fn line(width: f32, color: Hsla) -> Div {
    div()
        .h(rems(0.1875))
        .w(relative(width))
        .rounded_full()
        .bg(color)
}

fn pane(background: u32, text: Hsla, accent: Hsla, selected: Option<usize>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .p(rems(0.25))
        .flex()
        .flex_col()
        .gap(rems(0.0625))
        .bg(rgb(background))
        .children(NAMES.into_iter().enumerate().map(|(index, width)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(rems(0.25))
                .h(rems(0.6875))
                .px(rems(0.1875))
                .rounded(rems(0.125))
                .when(selected == Some(index), |row| row.bg(accent.opacity(0.25)))
                // Folders first, in the accent color as in the file lists.
                .child(
                    div()
                        .size(rems(0.3125))
                        .flex_none()
                        .rounded(rems(0.0625))
                        .bg(if index < 3 {
                            accent
                        } else {
                            text.opacity(0.45)
                        }),
                )
                .child(div().flex_1().min_w_0().child(line(width, text)))
        }))
}

/// A title bar with its tab, the sidebar, the active pane and the inactive one beside it.
/// `theme` only draws the outline, which must show on the window's own background.
pub(super) fn miniature(colors: [u32; 6], height: Rems, theme: OxydeTheme) -> Div {
    let [background, active_background, sidebar, surface, text, accent] = colors;
    let (text, accent): (Hsla, Hsla) = (rgb(text).into(), rgb(accent).into());
    let radius = rems(0.25);
    div()
        .w_full()
        .h(height)
        .flex_none()
        .flex()
        .flex_col()
        .rounded(radius)
        .border(rems(0.0625))
        .border_color(outline(theme))
        .bg(rgb(sidebar))
        .child(
            div()
                .h(rems(0.875))
                .flex_none()
                .flex()
                .items_end()
                .pl(rems(0.375))
                .gap(rems(0.25))
                .child(
                    div()
                        .w(rems(3.0))
                        .h(rems(0.6875))
                        .px(rems(0.25))
                        .flex()
                        .items_center()
                        .rounded_t(rems(0.125))
                        .bg(rgb(surface))
                        .child(line(0.7, text)),
                )
                .child(
                    div()
                        .w(rems(2.25))
                        .h(rems(0.6875))
                        .flex()
                        .items_center()
                        .child(line(0.7, text.opacity(0.5))),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(relative(0.24))
                        .flex_none()
                        .px(rems(0.375))
                        .pt(rems(0.4375))
                        .flex()
                        .flex_col()
                        .gap(rems(0.375))
                        .children(
                            [0.8, 0.6, 0.9, 0.5].map(|width| line(width, text.opacity(0.55))),
                        ),
                )
                .child(pane(active_background, text, accent, Some(SELECTED)))
                .child(
                    pane(background, text.opacity(0.7), accent, None)
                        .rounded_br(rems(0.1875))
                        .max_w(relative(0.3)),
                ),
        )
}
