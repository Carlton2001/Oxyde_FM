//! A card of the gallery filled by its picture, whose name shows over it when the card is
//! under the pointer, selected alone or renamed.
use super::super::cloud_status::sized_cloud_status_icon;
use super::super::presentation::drag_handle;
use super::super::thumbnails::render_gallery_picture;
use super::{CardBody, CARD_NAME_HEIGHT, CARD_RADIUS, GRID_CARD_CONTROL_INSET, NAME_OVERLAY_LINES};
use crate::components::icons::{get_preview_type, render_file_icon, PreviewType};
use crate::elements::checkbox::CHECKBOX_SIZE;
use crate::scale::rem_pixels;
use crate::style::{CARD_BORDER, HIDDEN_OPACITY};
use gpui::prelude::*;
use gpui::*;

/// The selection's color shows around a selected picture.
const SELECTED_INSET: Rems = rems(0.25);
/// Room of the shade above the name, which it fades into.
const SHADE_RISE: Rems = rems(1.25);
const NAME_PADDING: Rems = rems(0.4375);
const NAME_BOTTOM: Rems = rems(0.25);
/// What the checkbox, or a mark, takes of its corner.
const CORNER: Rems = rems(GRID_CARD_CONTROL_INSET.0 + CARD_BORDER.0 + CHECKBOX_SIZE.0);
/// The shade where the name starts, and under its last line.
const SHADE: (f32, f32) = (0.5, 0.72);

/// `size` is the card's, its border included.
pub(in super::super) fn picture(
    card: Stateful<Div>,
    body: CardBody<'_>,
    size: Size<Pixels>,
) -> Stateful<Div> {
    // From the inside of the card's border, which shows over the picture.
    let inset = if body.is_selected {
        SELECTED_INSET
    } else {
        rems(-CARD_BORDER.0)
    };
    let around = 2.0 * (rem_pixels(inset) + rem_pixels(CARD_BORDER));
    let size = size.map(|side| (side - around).max(px(1.0)));
    let radius = if body.is_selected {
        rems(CARD_RADIUS.0 - SELECTED_INSET.0 / 2.0)
    } else {
        CARD_RADIUS
    };
    let icon = {
        let (path, icon) = (body.path.clone(), body.icon);
        let (theme, system) = (body.theme, body.use_system_icons);
        move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(render_file_icon(
                    path.clone(),
                    icon,
                    rems(2.5),
                    &theme,
                    system,
                    true,
                ))
                .into_any_element()
        }
    };
    let image = render_gallery_picture(body.file, &body.pid, icon, size, radius.into());
    let video = get_preview_type(&body.file.name) == PreviewType::Video;
    card.child(
        div()
            .absolute()
            .inset(inset)
            .rounded(radius)
            // Until the picture comes.
            .bg(body.theme.text.opacity(0.06))
            .when(body.dimmed(), |area| area.opacity(HIDDEN_OPACITY))
            // The whole picture drags: a rectangle starts between the cards, or with Ctrl
            // or Shift.
            .child(drag_handle(div().flex().child(image), &body.h))
            .child(
                div()
                    .absolute()
                    .top(rems(GRID_CARD_CONTROL_INSET.0 + CARD_BORDER.0))
                    .right(rems(GRID_CARD_CONTROL_INSET.0 + CARD_BORDER.0))
                    .flex()
                    .gap(rems(0.25))
                    .when_some(body.file.cloud_status, |marks, status| {
                        marks.child(
                            div()
                                .rounded_full()
                                .bg(body.theme.badge_surface)
                                .p(rems(0.125))
                                .child(sized_cloud_status_icon(status, &body.theme, CHECKBOX_SIZE)),
                        )
                    })
                    .when(video, |marks| marks.child(video_mark())),
            ),
    )
    .when(body.expanded || body.editing_view.is_some(), |card| {
        card.child(name(&body, size.height, inset, radius))
    })
}

/// Without a type under its name, what tells a video from a photo.
fn video_mark() -> Div {
    div()
        .size(rems(1.25))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(black().opacity(0.5))
        .child(
            svg()
                .path("icons/play.svg")
                .size(rems(0.6875))
                .text_color(white()),
        )
}

/// White on a shade in every theme: it is the picture that lies under it. It takes the
/// lines it needs, as in the grid, but no more than a picture of this `height` holds under
/// the checkbox and the marks of its corners.
fn name(body: &CardBody<'_>, height: Pixels, inset: Rems, radius: Rems) -> Div {
    let editing = body.editing_view.is_some();
    let marked = body.show_checkboxes
        || body.file.cloud_status.is_some()
        || get_preview_type(&body.file.name) == PreviewType::Video;
    let corner = if marked { CORNER } else { rems(0.0) };
    let room = height - rem_pixels(NAME_BOTTOM) - rem_pixels(corner);
    let held = (room / rem_pixels(CARD_NAME_HEIGHT)).max(0.0) as usize;
    let lines = if editing {
        1
    } else {
        held.clamp(1, NAME_OVERLAY_LINES)
    };
    // Too low for one line under them: it stays between them.
    let beside = marked && held == 0 && !editing;
    let shade = |from: f32, to: f32| {
        linear_gradient(
            180.0,
            linear_color_stop(black().opacity(from), 0.0),
            linear_color_stop(black().opacity(to), 1.0),
        )
    };
    div()
        .absolute()
        .left(inset)
        .right(inset)
        .bottom(inset)
        .max_h_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .when(!editing, |strip| {
            strip.child(div().h(SHADE_RISE).min_h_0().bg(shade(0.0, SHADE.0)))
        })
        .child(
            div()
                .flex_none()
                .rounded_b(radius)
                .px(if beside { corner } else { NAME_PADDING })
                .pb(NAME_BOTTOM)
                .map(|strip| {
                    if editing {
                        strip.pt(NAME_BOTTOM).bg(body.fill)
                    } else {
                        strip.bg(shade(SHADE.0, SHADE.1))
                    }
                })
                .child(
                    div()
                        .w_full()
                        .line_height(CARD_NAME_HEIGHT)
                        .text_center()
                        .text_size(rems(0.75))
                        .text_color(if editing { body.theme.text } else { white() })
                        .map(|text| {
                            if lines > 1 {
                                // GPUI cuts a middle ellipsis to a single line.
                                text.line_clamp(lines).text_ellipsis()
                            } else {
                                text.h(CARD_NAME_HEIGHT)
                                    .text_ellipsis_middle()
                                    .overflow_hidden()
                            }
                        })
                        .child(body.name(true)),
                ),
        )
}
