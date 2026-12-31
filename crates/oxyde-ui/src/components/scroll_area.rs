//! Locally owned scrolling for forms and menus, using the shared scrollbar skin.
use super::scrollbar::{
    drag_scrolled, render_scrollbar_with_pointer, ScrollbarAxis, ScrollbarState, TRACK_WIDTH,
};
use crate::theme::ThemeContext;
use gpui::{prelude::*, *};
use std::collections::HashMap;

#[derive(Default)]
struct ScrollAreaState {
    scroll: ScrollHandle,
    viewport: Size<Pixels>,
    maximum: Point<Pixels>,
    origins: HashMap<String, Point<f32>>,
    grab: f32,
    drag: Option<(ScrollbarAxis, String, f32, f32)>,
}

impl ScrollbarState for ScrollAreaState {
    fn scrollbar_origins(&mut self) -> &mut HashMap<String, Point<f32>> {
        &mut self.origins
    }
    fn set_grab_offset(&mut self, offset: f32) {
        self.grab = offset;
    }
}

impl ScrollAreaState {
    fn move_drag(&mut self, position: Point<Pixels>) {
        let Some((axis, track, viewport, content)) = &self.drag else {
            return;
        };
        let Some(origin) = self.origins.get(track) else {
            return;
        };
        let mut offset = self.scroll.offset();
        match axis {
            ScrollbarAxis::Vertical => {
                offset.y = px(-drag_scrolled(
                    *viewport,
                    *content,
                    *viewport,
                    position.y.as_f32() - origin.y,
                    self.grab,
                ))
            }
            ScrollbarAxis::Horizontal => {
                offset.x = px(-drag_scrolled(
                    *viewport,
                    *content,
                    *viewport,
                    position.x.as_f32() - origin.x,
                    self.grab,
                ))
            }
        }
        self.scroll.set_offset(offset);
    }
}

/// What scrolls the area `id`, for its owner to bring a part into view.
pub(crate) fn handle(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    let state = window.use_keyed_state(id.into(), cx, |_, _| ScrollAreaState::default());
    state.read(cx).scroll.clone()
}

/// The caller retains the viewport ID, content, padding and size constraints.
/// The outer flex frame must constrain the viewport whenever scrolling is needed.
pub(crate) fn scroll_area(
    id: impl Into<ElementId>,
    frame: Div,
    viewport: Stateful<Div>,
    horizontal: bool,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let state = window.use_keyed_state(id.into(), cx, |_, _| ScrollAreaState::default());
    let data = state.read(cx);
    let scroll = data.scroll.clone();
    let metrics = data.viewport;
    let maximum = data.maximum;
    // The wheel moves the handle past the ends, until the viewport bounds it at prepaint.
    let drawn = point(
        scroll.offset().x.clamp(-maximum.x, px(0.0)),
        scroll.offset().y.clamp(-maximum.y, px(0.0)),
    );
    let dragging = data.drag.as_ref().map(|drag| drag.0);
    let overflow_v = maximum.y > px(0.0);
    let overflow_h = horizontal && maximum.x > px(0.0);
    let suffix = format!("form-scroll-{:?}", state.entity_id());
    let theme = *cx.theme();
    let mut frame = frame
        .relative()
        .flex()
        .flex_col()
        .min_h_0()
        .min_w_0()
        .child(
            viewport
                .min_h_0()
                .min_w_0()
                .flex_shrink(1.0)
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .when(horizontal, |viewport| viewport.overflow_x_scroll())
                .when(overflow_v, |viewport| viewport.mr(TRACK_WIDTH))
                .when(overflow_h, |viewport| viewport.mb(TRACK_WIDTH))
                .on_scroll(|_, window, _| window.refresh()),
        );
    for axis in [ScrollbarAxis::Vertical, ScrollbarAxis::Horizontal] {
        if axis == ScrollbarAxis::Horizontal && !horizontal {
            continue;
        }
        let (viewport, maximum, offset) = if axis == ScrollbarAxis::Vertical {
            (metrics.height, maximum.y, drawn.y)
        } else {
            (metrics.width, maximum.x, drawn.x)
        };
        let owner = window.window_handle();
        let rail = render_scrollbar_with_pointer(
            theme,
            state.clone(),
            axis,
            viewport.as_f32(),
            (viewport + maximum).as_f32(),
            -offset.as_f32(),
            dragging == Some(axis),
            suffix.clone(),
            None,
            scroll.clone(),
            move |state, track, viewport, content, position, cx| {
                state.drag = Some((axis, track, viewport, content));
                state.move_drag(position);
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |_, window, _| window.refresh());
                });
            },
        );
        frame = frame.child(
            div()
                .absolute()
                .inset_0()
                .when(axis == ScrollbarAxis::Vertical && overflow_h, |rail| {
                    rail.bottom(TRACK_WIDTH)
                })
                .when(axis == ScrollbarAxis::Horizontal && overflow_v, |rail| {
                    rail.right(TRACK_WIDTH)
                })
                .child(rail),
        );
    }
    let measure = state.clone();
    frame.child(
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let changed = measure.update(cx, |state, _| {
                    let metrics = (state.scroll.bounds().size, state.scroll.max_offset());
                    let changed = metrics != (state.viewport, state.maximum)
                        || state.scroll.offset() != drawn;
                    (state.viewport, state.maximum) = metrics;
                    changed
                });
                if changed {
                    crate::elements::redraw::at_next_frame(window);
                }
                let movement = measure.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || movement.read(cx).drag.is_none() {
                        return;
                    }
                    let position = super::popup::owner_point(window, cx, event.position);
                    movement.update(cx, |state, _| {
                        if event.dragging() {
                            state.move_drag(position);
                        } else {
                            state.drag = None;
                        }
                    });
                    window.refresh();
                });
                let release = measure.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && release.update(cx, |state, _| state.drag.take().is_some())
                    {
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .size_0(),
    )
}

#[cfg(test)]
#[path = "scroll_area/tests/drag.rs"]
mod tests;
