use super::Viewer;
use crate::style::TabularFigures;
use crate::theme::ThemeContext;
use gpui::{prelude::*, *};
use std::sync::Arc;

pub(super) struct ImageView {
    scale: f32,
    offset: Point<Pixels>,
    target: Bounds<Pixels>,
    drag: Option<Point<Pixels>>,
    zooming_until: Option<std::time::Instant>,
    /// Text shown briefly over the image: its zoom relative to its real size after a
    /// change, or the outcome of a copy.
    notice: Option<(SharedString, std::time::Instant)>,
    /// Fullscreen and detached state of the last frame: any change restarts the zoom.
    presentation: (bool, bool),
    /// Top of the label row, under the unzoomed image, from the last paint.
    labels_top: Pixels,
    /// Clock of the animation shown, restarted when the image changes.
    animation: Option<(ImageId, std::time::Instant)>,
    /// Draws the animation again when the frame of this image ends.
    next_frame: Option<(ImageId, Task<()>)>,
    /// The animation's frame last painted.
    pub(super) frame: usize,
    /// The image's width in pixels, which the zoom's percentage counts against.
    natural_width: f32,
}
const NOTICE_TIME: std::time::Duration = std::time::Duration::from_millis(1200);
impl Default for ImageView {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: Point::default(),
            target: Bounds::default(),
            drag: None,
            zooming_until: None,
            notice: None,
            presentation: (false, false),
            labels_top: Pixels::ZERO,
            animation: None,
            next_frame: None,
            frame: 0,
            natural_width: 1.0,
        }
    }
}
impl Viewer {
    /// Only pictures and videos go fullscreen.
    pub(super) fn fullscreen_capable(&self) -> bool {
        matches!(self.content, super::content::Content::Image(..))
            || (self.native_media && !self.audio)
    }

    pub(super) fn toggle_preview_fullscreen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.is_fullscreen() {
            self.exit_fullscreen(window, cx);
        } else if self.detached {
            window.toggle_fullscreen();
            window.focus(&self.focus, cx);
        } else {
            self.fullscreen_pending = true;
            self.fullscreen_temporary = true;
            self.detach(window, cx);
        }
        cx.notify();
    }

    pub(super) fn exit_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen_temporary {
            super::media_overlay::release_surface_overlays(window);
            crate::components::tool_window::close_transients(window, cx);
            window.remove_window();
        } else {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// The image with its technical labels just below it, which fullscreen leaves out.
    pub(super) fn render_image_with_labels(
        &mut self,
        image: Arc<RenderImage>,
        natural: Option<(u32, u32)>,
        fullscreen: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let labels = (!fullscreen).then(|| {
            let extension = self.file.as_ref().and_then(|file| {
                std::path::Path::new(&file.path)
                    .extension()
                    .map(|ext| ext.to_string_lossy().into_owned())
            });
            let labels = super::media_labels::image(&image, natural, extension.as_deref(), cx);
            let id: SharedString = format!("viewer-image-labels-{}", self.generation).into();
            super::media_labels::row(id, labels, cx)
        });
        self.render_interactive_image(image, fullscreen, labels, cx)
    }

    pub(super) fn render_interactive_image(
        &mut self,
        image: Arc<RenderImage>,
        fullscreen: bool,
        labels: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let presentation = (fullscreen, self.detached);
        if self.image_view.presentation != presentation {
            self.image_view = ImageView {
                presentation,
                ..ImageView::default()
            };
        }
        let handle = cx.entity().downgrade();
        let natural_width = image.size(0).width.0.max(1) as f32;
        self.image_view.natural_width = natural_width;
        let notice = self.render_notice(rems(if labels.is_some() { 3.0 } else { 1.0 }), cx);
        // Only fullscreen enlarges small images; windows show them at real size.
        let fit = if fullscreen {
            ObjectFit::Contain
        } else {
            ObjectFit::ScaleDown
        };
        let scale = self.image_view.scale;
        let offset = self.image_view.offset;
        let dragging = self.image_view.drag.is_some();
        let reserve = labels.is_some();
        let labels_top = self.image_view.labels_top;
        let animation = animation_clock(&mut self.image_view.animation, &image);
        let zooming = self.image_view.drag.is_none()
            && self
                .image_view
                .zooming_until
                .is_some_and(|until| until > std::time::Instant::now());
        div()
            .id("viewer-image")
            .size_full()
            .relative()
            .overflow_hidden()
            .when(self.image_view.drag.is_some(), |surface| {
                surface.cursor(CursorStyle::ClosedHand)
            })
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, cx| {
                let view = &mut this.image_view;
                if event.modifiers.control {
                    return;
                }
                let delta = event.delta.pixel_delta(window.line_height()).y.as_f32();
                if !delta.is_finite() || delta == 0.0 {
                    return;
                }
                let next = (view.scale * (delta * 0.002).exp()).clamp(1.0, 32.0);
                this.zoom_image(next, event.position, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.activate(window, cx);
                    if event.click_count == 1
                        && this.image_view.scale > 1.0
                        && this.image_view.target.contains(&event.position)
                    {
                        this.image_view.drag = Some(event.position);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    if this.image_view.drag.take().is_some() {
                        cx.notify();
                    }
                    return;
                }
                if let Some(previous) = this.image_view.drag {
                    this.image_view.offset += event.position - previous;
                    this.image_view.drag = Some(event.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.image_view.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.image_view.drag = None;
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        use raw_window_handle::HasWindowHandle;
                        if let Ok(handle) = HasWindowHandle::window_handle(window) {
                            crate::platform::platform().viewer_image_cursor(
                                handle.as_raw(),
                                zooming,
                                dragging,
                            );
                        }

                        // The image and the label row below it are centered together.
                        let row = if reserve {
                            super::media_labels::ROW_HEIGHT.to_pixels(window.rem_size())
                        } else {
                            Pixels::ZERO
                        };
                        let available = Bounds::new(
                            bounds.origin,
                            size(
                                bounds.size.width,
                                (bounds.size.height - row).max(Pixels::ZERO),
                            ),
                        );
                        let base = fit.get_bounds(available, image.size(0));
                        // Zoomed, the row waits at the bottom and the image stays above it.
                        let top = if scale > 1.0 {
                            available.bottom()
                        } else {
                            base.bottom()
                        } - bounds.top();
                        let dimensions = size(base.size.width * scale, base.size.height * scale);
                        let target = Bounds::new(
                            base.center() - point(dimensions.width / 2.0, dimensions.height / 2.0)
                                + offset,
                            dimensions,
                        );
                        let (frame, left) = animation.map_or((0, None), |started| {
                            let (frame, left) = animation_frame(&image, started.elapsed());
                            (frame, Some(left))
                        });
                        // A draw per frame of the picture rather than of the screen.
                        let next = left.filter(|_| !cx.reduce_motion() && window.is_visible());
                        let view = window.current_view();
                        let mut moved = false;
                        let _ = handle.update(cx, |this, cx| {
                            this.image_view.target = target;
                            this.image_view.frame = frame;
                            if reserve && this.image_view.labels_top != top {
                                this.image_view.labels_top = top;
                                moved = true;
                            }
                            if let Some(left) = next {
                                this.image_view.redraw_after(image.id, left, view, cx);
                            }
                            this.set_overlay_media(target, cx);
                        });
                        // Measured too late for this frame: a notification sent while
                        // drawing is dropped.
                        if moved {
                            crate::elements::redraw::at_next_frame(window);
                        }
                        window.with_content_mask(
                            Some(ContentMask { bounds: available }),
                            |window| {
                                let tiled = handle.update(cx, |this, cx| {
                                    this.paint_large_image(available, target, window, cx)
                                });
                                if matches!(tiled, Ok(true)) {
                                    return;
                                }
                                let _ = window.paint_image(
                                    available,
                                    target,
                                    Corners::default(),
                                    image.clone(),
                                    frame,
                                    false,
                                );
                            },
                        );
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when_some(labels, |surface, labels| {
                surface.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(labels_top)
                        .flex()
                        .justify_center()
                        .px(rems(0.5))
                        .pt(rems(0.375))
                        .child(labels),
                )
            })
            .children(notice)
            .into_any_element()
    }

    /// The notice shown over the content, `bottom` above its lower edge.
    pub(super) fn render_notice(&self, bottom: Rems, cx: &App) -> Option<Div> {
        let (text, until) = self.image_view.notice.as_ref()?;
        if *until <= std::time::Instant::now() {
            return None;
        }
        let theme = cx.theme();
        let notice = div()
            .px(rems(0.625))
            .py(rems(0.25))
            .rounded_md()
            .bg(theme.surface)
            .border(rems(0.0625))
            .border_color(theme.border)
            .text_color(theme.text)
            .text_size(rems(0.8125))
            .tabular_figures()
            .child(text.clone());
        Some(
            div()
                .absolute()
                .bottom(bottom)
                .left_0()
                .right_0()
                .px(rems(0.5))
                .flex()
                .justify_center()
                .child(notice),
        )
    }
}

fn anchored_offset(
    offset: Point<Pixels>,
    cursor: Point<Pixels>,
    center: Point<Pixels>,
    ratio: f32,
) -> Point<Pixels> {
    offset + (cursor - center) * (1.0 - ratio)
}

#[cfg(test)]
#[path = "tests/image_interaction.rs"]
mod tests;
/// Start of the animation clock, kept while the same multi-frame image is shown.
fn animation_clock(
    clock: &mut Option<(ImageId, std::time::Instant)>,
    image: &RenderImage,
) -> Option<std::time::Instant> {
    if image.frame_count() < 2 {
        *clock = None;
        return None;
    }
    match clock {
        Some((id, started)) if *id == image.id => Some(*started),
        _ => {
            let started = std::time::Instant::now();
            *clock = Some((image.id, started));
            Some(started)
        }
    }
}

impl ImageView {
    /// Notifies `view` once the frame of `image`, shown for `left` more, ends.
    fn redraw_after(
        &mut self,
        image: ImageId,
        left: std::time::Duration,
        view: EntityId,
        cx: &mut Context<Viewer>,
    ) {
        if self
            .next_frame
            .as_ref()
            .is_some_and(|(pending, _)| *pending == image)
        {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |this, cx| {
                this.image_view.next_frame = None;
                App::notify(cx, view);
            });
        });
        self.next_frame = Some((image, task));
    }
}

/// The frame shown after `elapsed`, looping over the frames' own delays, and the
/// time it has left.
fn animation_frame(
    image: &RenderImage,
    elapsed: std::time::Duration,
) -> (usize, std::time::Duration) {
    let delay = |index: usize| {
        std::time::Duration::from(image.delay(index))
            .as_millis()
            .max(1)
    };
    let total: u128 = (0..image.frame_count()).map(delay).sum();
    let mut remaining = elapsed.as_millis() % total.max(1);
    for index in 0..image.frame_count() {
        let delay = delay(index);
        if remaining < delay {
            let left = (delay - remaining) as u64;
            return (index, std::time::Duration::from_millis(left));
        }
        remaining -= delay;
    }
    (0, std::time::Duration::from_millis(delay(0) as u64))
}

impl Viewer {
    /// Zooms the image to `next` times its fitted size, keeping `anchor` in place,
    /// and shows the zoom's percentage for a moment.
    pub(super) fn zoom_image(&mut self, next: f32, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        let view = &mut self.image_view;
        let natural_width = view.natural_width;
        let ratio = next / view.scale;
        let percent = (view.target.size.width.as_f32() * ratio / natural_width * 100.0)
            .round()
            .max(1.0) as u32;
        let center = view.target.center();
        view.offset = anchored_offset(view.offset, anchor, center, ratio);
        view.scale = next;
        view.zooming_until =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(180));
        if next == 1.0 {
            view.offset = Point::default();
        }
        self.show_notice(format!("{percent}%").into(), cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .image_view
                    .zooming_until
                    .is_some_and(|until| until <= std::time::Instant::now())
                {
                    this.image_view.zooming_until = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows `text` over the content for the time to read it.
    pub(super) fn show_notice(&mut self, text: SharedString, cx: &mut Context<Self>) {
        let time = crate::app::reading_time(&text).max(NOTICE_TIME);
        self.image_view.notice = Some((text, std::time::Instant::now() + time));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .image_view
                    .notice
                    .as_ref()
                    .is_some_and(|(_, until)| *until <= std::time::Instant::now())
                {
                    this.image_view.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Ctrl-free + and - zoom the shown image by steps, 0 fits it again.
    pub(super) fn zoom_image_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let scale = self.image_view.scale;
        let next = match key {
            "+" | "=" | "add" => scale * 1.25,
            "-" | "subtract" => scale / 1.25,
            "0" => 1.0,
            _ => return false,
        };
        let center = self.image_view.target.center();
        self.zoom_image(next.clamp(1.0, 32.0), center, cx);
        true
    }
}
