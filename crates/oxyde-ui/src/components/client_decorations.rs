//! Window moves, frame and edge resizes for Linux compositors that leave decorations to the
//! application. Windows keeps native caption, borders and hit-testing: only the title area's
//! system menu needs help there.
#[cfg(target_os = "linux")]
use gpui::prelude::FluentBuilder;
use gpui::*;

pub(crate) trait ClientDecorationsExt: InteractiveElement + Sized {
    /// Title area: drag moves, double-click maximizes, right-click opens the window menu.
    fn client_drag_area(self) -> Self {
        #[cfg(target_os = "linux")]
        {
            self.on_mouse_down(MouseButton::Left, |event, window, _| {
                let maximize = event.click_count == 2;
                // The move starts past the drag threshold, so a shaky double-click still reaches the window.
                PENDING_MOVE.set((!maximize).then_some(event.position));
                if maximize && window.is_resizable() {
                    window.zoom_window();
                }
            })
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                window.show_window_menu(event.position);
            })
        }
        #[cfg(target_os = "windows")]
        {
            self.on_mouse_up(MouseButton::Right, |_, window, _| {
                if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
                    if let Err(error) =
                        crate::platform::platform().show_window_system_menu(handle.as_raw())
                    {
                        log::warn!("Cannot open the window menu: {error}");
                    }
                }
            })
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            self
        }
    }
}
impl<T: InteractiveElement> ClientDecorationsExt for T {}

/// Wrap a window root. On Linux with client decorations, a transparent margin carries the
/// shadow and the resize zones; tiled, maximized and fullscreen sides have none.
pub(crate) fn frame(
    content: impl IntoElement + Styled,
    border: Hsla,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    #[cfg(target_os = "linux")]
    {
        let Decorations::Client { tiling } = window.window_decorations() else {
            // sway takes the decorations over when it tiles a window already drawn with ours.
            return div()
                .size_full()
                .child(pointer_area(None))
                .child(content)
                .into_any_element();
        };
        window.set_client_inset(MARGIN);
        let margin = margin(tiling);
        let side = |tiled: bool| if tiled { px(0.0) } else { px(1.0) };
        let corners = inner_corners(window);
        // Every window fills its frame with an opaque background.
        window.set_client_opaque_area(Some((content_bounds(window), corners)));
        let shadow = shadows(super::backdrop::activity(window, cx));
        div()
            .size_full()
            .pt(margin.top)
            .pr(margin.right)
            .pb(margin.bottom)
            .pl(margin.left)
            // Window-wide, as the pointer may leave the title area before the threshold.
            .child(
                canvas(
                    |_, _, _| (),
                    |_, _, window, _| {
                        window.on_mouse_event(|event: &MouseMoveEvent, phase, window, _| {
                            let Some(pressed) = PENDING_MOVE.get() else {
                                return;
                            };
                            if phase != DispatchPhase::Bubble
                                || event.pressed_button != Some(MouseButton::Left)
                            {
                                return;
                            }
                            let travel = event.position - pressed;
                            if travel.x.as_f32().hypot(travel.y.as_f32()) >= MOVE_THRESHOLD {
                                PENDING_MOVE.set(None);
                                window.start_window_move();
                            }
                        });
                        window.on_mouse_event(|_: &MouseUpEvent, _, _, _| PENDING_MOVE.set(None));
                    },
                )
                .absolute()
                .size_0(),
            )
            // Only the frame and the resize band take the pointer; the rest of the shadow lets
            // clicks through to what lies beneath, as GTK does.
            .child(pointer_area(Some(tiling)))
            .when(window.is_resizable(), |frame| {
                frame
                    .child(
                        canvas(
                            move |_, window, _| {
                                resize_zones(window.viewport_size(), tiling)
                                    .map(|(edge, zone)| {
                                        (edge, window.insert_hitbox(zone, HitboxBehavior::Normal))
                                    })
                                    .collect::<Vec<_>>()
                            },
                            |_, zones, window, _| {
                                for (edge, hitbox) in &zones {
                                    window.set_cursor_style(resize_cursor(*edge), hitbox);
                                }
                            },
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        if let Some(edge) =
                            resize_edge(event.position, window.viewport_size(), tiling)
                        {
                            window.start_window_resize(edge);
                            cx.stop_propagation();
                        }
                    })
            })
            .child(
                round(div(), corners, ALL)
                    .relative()
                    .size_full()
                    .when(!tiling.is_tiled(), |window_area| window_area.shadow(shadow))
                    .child(round(content, corners, ALL))
                    // Drawn over the content so the border takes no layout space.
                    .child(
                        round(div(), corners, ALL)
                            .absolute()
                            .inset_0()
                            .border_color(border)
                            .border_t(side(tiling.top))
                            .border_r(side(tiling.right))
                            .border_b(side(tiling.bottom))
                            .border_l(side(tiling.left)),
                    ),
            )
            .into_any_element()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (border, window, cx);
        content.into_any_element()
    }
}

/// Radii for backgrounds reaching a window corner. GPUI clips to rectangles only, so each must
/// round itself; they lie under the border, hence the outline's own radius. None on Windows,
/// which rounds natively, or where a corner meets a screen edge.
pub(crate) fn inner_corners(window: &Window) -> Corners<Pixels> {
    #[cfg(target_os = "linux")]
    if let Decorations::Client { tiling } = window.window_decorations() {
        if !window.is_fullscreen() && !window.is_maximized() {
            return rounded_corners(tiling, CORNER_RADIUS);
        }
    }
    let _ = window;
    Corners::default()
}

/// Applies the `corners` radii selected by `mask` to `element`.
pub(crate) fn round<E: Styled>(mut element: E, corners: Corners<Pixels>, mask: Corners<bool>) -> E {
    let pick = |radius: Pixels, keep: bool| keep.then_some(radius.into());
    let style = &mut element.style().corner_radii;
    style.top_left = pick(corners.top_left, mask.top_left).or(style.top_left);
    style.top_right = pick(corners.top_right, mask.top_right).or(style.top_right);
    style.bottom_right = pick(corners.bottom_right, mask.bottom_right).or(style.bottom_right);
    style.bottom_left = pick(corners.bottom_left, mask.bottom_left).or(style.bottom_left);
    element
}

/// Corners of an edge, for `round`.
#[cfg(target_os = "linux")]
const ALL: Corners<bool> = Corners {
    top_left: true,
    top_right: true,
    bottom_right: true,
    bottom_left: true,
};
pub(crate) const TOP: Corners<bool> = Corners {
    top_left: true,
    top_right: true,
    bottom_right: false,
    bottom_left: false,
};

/// Window area showing content: the viewport less the Linux shadow margin.
pub(crate) fn content_bounds(window: &Window) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    #[cfg(target_os = "linux")]
    if let Decorations::Client { tiling } = window.window_decorations() {
        let margin = margin(tiling);
        return Bounds::new(
            point(margin.left, margin.top),
            size(
                (viewport.width - margin.left - margin.right).max(px(0.0)),
                (viewport.height - margin.top - margin.bottom).max(px(0.0)),
            ),
        );
    }
    Bounds::new(Point::default(), viewport)
}

/// Window size giving `content` its size once the Linux shadow margin is added.
pub(crate) fn window_size_for(content: Size<Pixels>, window: &Window) -> Size<Pixels> {
    let shown = content_bounds(window).size;
    let viewport = window.viewport_size();
    size(
        content.width + viewport.width - shown.width,
        content.height + viewport.height - shown.height,
    )
}

#[cfg(target_os = "linux")]
thread_local! {
    /// Where a press in a title area waits for the drag threshold before moving the window.
    static PENDING_MOVE: std::cell::Cell<Option<Point<Pixels>>> = const { std::cell::Cell::new(None) };
}

/// GTK's default drag threshold, in logical pixels.
#[cfg(target_os = "linux")]
const MOVE_THRESHOLD: f32 = 8.0;

/// How far a corner's resize zone runs along each of its edges past the corner square, as
/// GTK's corner handles.
#[cfg(target_os = "linux")]
const CORNER_GRAB: Pixels = px(24.0);

/// libadwaita's window shadow (`window.csd`), lighter and tighter in the backdrop, with its
/// 1 px contact ring. CSS blurs are twice the Gaussian deviation GPUI takes as its radius,
/// which it spreads over three deviations: the widest layer ends at `MARGIN`.
#[cfg(target_os = "linux")]
fn shadows(activity: f32) -> Vec<BoxShadow> {
    let mix = |backdrop: f32, active: f32| backdrop + (active - backdrop) * activity;
    let layer = |alpha: f32, blur: f32, spread: f32| BoxShadow {
        color: hsla(0.0, 0.0, 0.0, alpha),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(blur / 2.0),
        spread_radius: px(spread),
        inset: false,
    };
    vec![
        layer(mix(0.0, 0.15), 14.0, 5.0),
        layer(mix(0.08, 0.10), mix(10.0, 5.0), mix(5.0, 2.0)),
        layer(0.05, 0.0, 1.0),
    ]
}

/// Transparent margin holding the shadow: its widest layer spreads 5 px, then blurs over
/// three deviations of 7 px.
#[cfg(target_os = "linux")]
const MARGIN: Pixels = px(26.0);

/// Width of the resize band along the frame, inside the margin, as GTK 4's resize handles.
#[cfg(target_os = "linux")]
const RESIZE_BAND: Pixels = px(12.0);

/// Radius of the window outline, as in Soliton.
#[cfg(target_os = "linux")]
const CORNER_RADIUS: Pixels = px(10.0);

/// A corner is rounded only when both of its sides float free.
#[cfg(target_os = "linux")]
fn rounded_corners(tiling: Tiling, radius: Pixels) -> Corners<Pixels> {
    let corner = |a: bool, b: bool| if a || b { px(0.0) } else { radius };
    Corners {
        top_left: corner(tiling.top, tiling.left),
        top_right: corner(tiling.top, tiling.right),
        bottom_right: corner(tiling.bottom, tiling.right),
        bottom_left: corner(tiling.bottom, tiling.left),
    }
}

#[cfg(target_os = "linux")]
fn margin(tiling: Tiling) -> Edges<Pixels> {
    let side = |tiled: bool| if tiled { px(0.0) } else { MARGIN };
    Edges {
        top: side(tiling.top),
        right: side(tiling.right),
        bottom: side(tiling.bottom),
        left: side(tiling.left),
    }
}

/// Non-overlapping zones of the margin. A corner between two free sides also runs
/// `CORNER_GRAB` along both edges; tiled sides have no zone.
#[cfg(target_os = "linux")]
fn resize_zones(
    size: Size<Pixels>,
    tiling: Tiling,
) -> impl Iterator<Item = (ResizeEdge, Bounds<Pixels>)> {
    let outer = margin(tiling);
    let Edges {
        top,
        right,
        bottom,
        left,
    } = band(tiling);
    // The band lies against the frame: zones are laid out in the area it bounds, then moved.
    let shift = point(outer.left - left, outer.top - top);
    let width = size.width - (outer.left - left) - (outer.right - right);
    let height = size.height - (outer.top - top) - (outer.bottom - bottom);
    let (inner_width, inner_height) = (width - left - right, height - top - bottom);
    let grab_x = CORNER_GRAB.min((inner_width / 2.0).max(px(0.0)));
    let grab_y = CORNER_GRAB.min((inner_height / 2.0).max(px(0.0)));
    let free = |a: Pixels, b: Pixels| a > px(0.0) && b > px(0.0);
    let (top_left, top_right) = (free(top, left), free(top, right));
    let (bottom_left, bottom_right) = (free(bottom, left), free(bottom, right));
    let along = |corner: bool, grab: Pixels| if corner { grab } else { px(0.0) };
    let zone = |x, y, w, h| Bounds::new(point(x, y), gpui::size(w, h));
    let mut zones = Vec::with_capacity(12);
    if top_left {
        zones.push((
            ResizeEdge::TopLeft,
            zone(px(0.0), px(0.0), left + grab_x, top),
        ));
        zones.push((ResizeEdge::TopLeft, zone(px(0.0), top, left, grab_y)));
    }
    if top_right {
        zones.push((
            ResizeEdge::TopRight,
            zone(width - right - grab_x, px(0.0), right + grab_x, top),
        ));
        zones.push((
            ResizeEdge::TopRight,
            zone(width - right, top, right, grab_y),
        ));
    }
    if bottom_left {
        zones.push((
            ResizeEdge::BottomLeft,
            zone(px(0.0), height - bottom, left + grab_x, bottom),
        ));
        zones.push((
            ResizeEdge::BottomLeft,
            zone(px(0.0), height - bottom - grab_y, left, grab_y),
        ));
    }
    if bottom_right {
        zones.push((
            ResizeEdge::BottomRight,
            zone(
                width - right - grab_x,
                height - bottom,
                right + grab_x,
                bottom,
            ),
        ));
        zones.push((
            ResizeEdge::BottomRight,
            zone(width - right, height - bottom - grab_y, right, grab_y),
        ));
    }
    let top_start = if top_left { left + grab_x } else { px(0.0) };
    let top_end = if top_right {
        width - right - grab_x
    } else {
        width
    };
    zones.push((
        ResizeEdge::Top,
        zone(top_start, px(0.0), top_end - top_start, top),
    ));
    let bottom_start = if bottom_left { left + grab_x } else { px(0.0) };
    let bottom_end = if bottom_right {
        width - right - grab_x
    } else {
        width
    };
    zones.push((
        ResizeEdge::Bottom,
        zone(
            bottom_start,
            height - bottom,
            bottom_end - bottom_start,
            bottom,
        ),
    ));
    let left_start = top + along(top_left, grab_y);
    let left_end = height - bottom - along(bottom_left, grab_y);
    zones.push((
        ResizeEdge::Left,
        zone(px(0.0), left_start, left, left_end - left_start),
    ));
    let right_start = top + along(top_right, grab_y);
    let right_end = height - bottom - along(bottom_right, grab_y);
    zones.push((
        ResizeEdge::Right,
        zone(width - right, right_start, right, right_end - right_start),
    ));
    zones
        .into_iter()
        .filter(|(_, zone)| !zone.is_empty())
        .map(move |(edge, zone)| (edge, Bounds::new(zone.origin + shift, zone.size)))
}

/// Resize band of each side; tiled sides have none.
#[cfg(target_os = "linux")]
fn band(tiling: Tiling) -> Edges<Pixels> {
    let side = |tiled: bool| if tiled { px(0.0) } else { RESIZE_BAND };
    Edges {
        top: side(tiling.top),
        right: side(tiling.right),
        bottom: side(tiling.bottom),
        left: side(tiling.left),
    }
}

/// Limits the pointer to the frame drawn around a window tiled so. Without that frame
/// (`None`) the whole surface takes it again: a region left from before would be the size the
/// window had then.
#[cfg(target_os = "linux")]
fn pointer_area(frame: Option<Tiling>) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            let region = frame
                .map(|tiling| input_region(content_bounds(window), tiling, window.is_resizable()));
            let last = window.use_keyed_state("client-input-region", cx, |_, _| None);
            if *last.read(cx) != region {
                last.update(cx, |last, _| *last = region);
                window.set_input_region(region.as_ref().map(std::slice::from_ref));
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .size_0()
}

/// Surface area taking the pointer: the frame, with its resize band when resizable.
#[cfg(target_os = "linux")]
fn input_region(content: Bounds<Pixels>, tiling: Tiling, resizable: bool) -> Bounds<Pixels> {
    if !resizable {
        return content;
    }
    let Edges {
        top,
        right,
        bottom,
        left,
    } = band(tiling);
    Bounds::new(
        point(content.left() - left, content.top() - top),
        size(
            content.size.width + left + right,
            content.size.height + top + bottom,
        ),
    )
}

#[cfg(target_os = "linux")]
fn resize_edge(position: Point<Pixels>, size: Size<Pixels>, tiling: Tiling) -> Option<ResizeEdge> {
    // Half-open, unlike `Bounds::contains`, so adjacent zones never share a pixel.
    resize_zones(size, tiling)
        .find(|(_, zone)| {
            let end = zone.bottom_right();
            (zone.origin.x..end.x).contains(&position.x)
                && (zone.origin.y..end.y).contains(&position.y)
        })
        .map(|(edge, _)| edge)
}

#[cfg(target_os = "linux")]
fn resize_cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "client_decorations/tests/edges.rs"]
mod tests;
