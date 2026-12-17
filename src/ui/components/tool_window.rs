use crate::ui::components::client_decorations::ClientDecorationsExt;
use crate::ui::components::tooltip::NativeTooltipExt;
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// Listen during paint so a captured drag continues outside the window's hitboxes.
pub(crate) fn pointer_drag<T: 'static>(
    handle: Entity<T>,
    movement: impl Fn(&mut T, &MouseMoveEvent, &mut Context<T>) + 'static,
    release: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let movement = std::rc::Rc::new(movement);
    let release = std::rc::Rc::new(release);
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moving = handle.clone();
            let movement = movement.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    moving.update(cx, |view, cx| movement(view, event, cx));
                }
            });
            let released = handle.clone();
            let release = release.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    released.update(cx, |view, cx| release(view, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Resize content-sized tool windows after layout, avoiding layout re-entry.
pub(crate) fn content_height_limit(window: &Window, cx: &App) -> Pixels {
    window
        .display(cx)
        .map(|display| {
            (display.visible_bounds().size.height - rems(5.0).to_pixels(window.rem_size()))
                .max(px(100.0))
        })
        .unwrap_or(px(900.0))
}

pub(crate) fn fit_content_height(height: Pixels, window: &mut Window, cx: &App) {
    fit_content_height_at_width(
        height,
        super::client_decorations::content_bounds(window).size.width,
        window,
        cx,
    );
}

/// Sizes are those of the content; the Linux shadow margin is added around them.
pub(crate) fn fit_content_height_at_width(
    height: Pixels,
    width: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let target = height.ceil().min(content_height_limit(window, cx));
    let shown = super::client_decorations::content_bounds(window).size;
    // Linux sizes are whole pixels, and a pixel of content past the frame would cover its corners.
    let tolerance = if cfg!(target_os = "linux") {
        px(0.5)
    } else {
        px(1.0)
    };
    if ((shown.height - target).abs() > tolerance || (shown.width - width).abs() > tolerance)
        && target > px(0.0)
    {
        let outer = super::client_decorations::window_size_for(size(width, target), window);
        window.on_next_frame(move |window, _| {
            window.resize(outer);
        });
    }
}

/// Rasterize the official SVG without changing its geometry, for WM_SETICON.
fn native_tool_icon(path: &str, cx: &App) -> Option<Vec<u8>> {
    let bytes = cx.asset_source().load(path).ok()??;
    let color: Rgba = cx.theme().accent.into();
    let stroke = format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.0) as u8,
        (color.g * 255.0) as u8,
        (color.b * 255.0) as u8
    );
    let svg = std::str::from_utf8(&bytes)
        .ok()?
        .replace("currentColor", &stroke);
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let rendered = renderer
        .render_parsed(
            &parsed,
            SvgSize::ExactSize(size(DevicePixels(48), DevicePixels(48))),
        )
        .ok()?;
    let mut rgba = rendered.as_bytes(0)?.to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = image::RgbaImage::from_raw(48, 48, rgba)?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    Some(png.into_inner())
}

/// Use the same official Lucide asset for the title and the native taskbar preview.
pub(crate) fn install_icon(path: &'static str, window: &mut Window) {
    install_icon_as(path, path, window);
}

/// As [`install_icon`], for a window whose icon another kind of window has too: its place
/// is saved under its own `key`.
pub(crate) fn install_icon_as(key: &'static str, path: &'static str, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        crate::ui::app::tool_geometry::observe(key, window, cx);
        let icon = native_tool_icon(path, cx).or_else(|| {
            cx.asset_source()
                .load("icons/logo.png")
                .ok()
                .flatten()
                .map(|bytes| bytes.into_owned())
        });
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            if let Err(error) =
                oxyde_lib::platform::platform().install_pointer_capture(handle.as_raw())
            {
                log::warn!("Cannot install tool pointer capture: {error}");
            }
            if let Some(icon) = icon {
                oxyde_lib::platform::platform().set_application_icon(handle.as_raw(), &icon);
            }
        }
    });
}

pub(crate) fn header(
    icon: impl Into<SharedString>,
    title: SharedString,
    window: &Window,
    allow_resize: bool,
    cx: &App,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    header_frame(
        icon.into(),
        title,
        window,
        allow_resize,
        cx,
        None,
        None,
        on_close,
    )
}

/// A header whose title reveals its full form, such as a path, in a fixed tooltip.
pub(crate) fn header_with_title_tooltip(
    icon: impl Into<SharedString>,
    title: SharedString,
    tooltip: Option<SharedString>,
    window: &Window,
    allow_resize: bool,
    cx: &App,
    actions: Option<AnyElement>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    header_frame(
        icon.into(),
        title,
        window,
        allow_resize,
        cx,
        actions,
        tooltip,
        on_close,
    )
}

pub(crate) fn header_with_actions(
    icon: &'static str,
    title: SharedString,
    window: &Window,
    allow_resize: bool,
    cx: &App,
    actions: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    header_frame(
        icon.into(),
        title,
        window,
        allow_resize,
        cx,
        Some(actions.into_any_element()),
        None,
        on_close,
    )
}

fn header_frame(
    icon: SharedString,
    title: SharedString,
    window: &Window,
    allow_resize: bool,
    cx: &App,
    actions: Option<AnyElement>,
    title_tooltip: Option<SharedString>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let theme = *cx.theme();
    let corners = super::client_decorations::inner_corners(window);
    let muted = super::backdrop::muted_title(window, cx);
    let on_close: super::window_controls::OnClose = std::rc::Rc::new(on_close);
    use super::window_controls::{render as window_controls, Side};
    super::client_decorations::round(div(), corners, super::client_decorations::TOP)
        .h(rems(2.25))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .bg(theme.surface)
        .border_b(rems(0.0625))
        .border_color(theme.border)
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .opacity(super::backdrop::content_opacity(window, cx))
                .child(window_controls(
                    Side::Left,
                    window.is_maximized(),
                    allow_resize,
                    corners.top_left,
                    muted,
                    cx,
                    on_close.clone(),
                ))
                .child(
                    div()
                        .px(rems(0.75))
                        .child(svg().path(icon).size(rems(1.0)).text_color(theme.text)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .client_drag_area()
                        .when(muted, |title| title.text_color(theme.text_muted))
                        .child(
                            div()
                                .id("tool-window-title")
                                .min_w_0()
                                .truncate()
                                .when_some(title_tooltip, |title, tooltip| {
                                    title.fixed_tooltip(
                                        crate::ui::components::tooltip::Tooltip::text(tooltip),
                                    )
                                })
                                .child(title),
                        ),
                )
                // Buttons touch each other, then leave the main title bar's space before the window controls.
                .when_some(actions, |header, actions| {
                    header
                        .child(actions)
                        .child(div().w(rems(0.5)).h_full().flex_none())
                })
                .child(window_controls(
                    Side::Right,
                    window.is_maximized(),
                    allow_resize,
                    corners.top_right,
                    muted,
                    cx,
                    on_close,
                )),
        )
}

/// A button of a secondary window's title bar, drawn as those of the main title
/// bar: a full-height square cell with a square hover fill.
pub(crate) fn title_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    tooltip: SharedString,
    enabled: bool,
    cx: &App,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use crate::ui::elements::bar_button;
    let theme = *cx.theme();
    bar_button::fill(
        bar_button::cell(id, super::title_bar::TITLEBAR_H),
        enabled,
        false,
        theme,
    )
    .fixed_tooltip(crate::ui::components::tooltip::Tooltip::text(tooltip))
    .when(enabled, |button| {
        button.on_mouse_down(MouseButton::Left, action)
    })
    .child(bar_button::icon(
        icon,
        bar_button::icon_color(enabled, false, theme),
    ))
}

/// Shared secondary-window footer, matching the recycle-bin properties modal.
/// The application's section title: small, muted and uppercase, after an optional icon.
pub(crate) fn section(label: SharedString, icon: Option<&'static str>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .items_center()
        .gap(rems(0.5))
        .text_size(rems(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .when_some(icon, |title, icon| {
            title.child(
                svg()
                    .path(icon)
                    .size(rems(0.8125))
                    .flex_none()
                    .text_color(theme.text),
            )
        })
        .child(label.to_uppercase())
}

pub(crate) fn footer(cx: &App) -> Div {
    div()
        .flex_none()
        .px(rems(1.0))
        .py(rems(0.625))
        // The windows' own line height: the file chooser's root keeps GPUI's taller one.
        .line_height(relative(1.25))
        .border_t(rems(0.0625))
        .border_color(cx.theme().border)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(rems(0.5))
}

pub(crate) fn action_button(
    id: impl Into<ElementId>,
    label: SharedString,
    primary: bool,
    cx: &App,
) -> Stateful<Div> {
    use crate::ui::elements::button::{action, button_style, ButtonVariant};
    action(button_style(
        div().id(id),
        *cx.theme(),
        if primary {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        },
        true,
    ))
    .tab_index(0)
    // Callers may supply icon/text children instead of the built-in label.
    // An empty text child still introduces an extra flex gap before them.
    .when(!label.is_empty(), |button| button.child(label))
}

/// Retire owned surfaces before their native owner is destroyed.
pub(crate) fn close_transients(window: &mut Window, cx: &mut App) {
    crate::ui::components::popup::close_for(window, cx);
    crate::ui::components::tooltip::hover::close_for(window, cx);
}
