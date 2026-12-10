//! Volume of every sound Oxyde plays (the Viewer's audio and video): a mute button
//! and a slider at the end of the player bar, in 5 % steps, with a bubble giving the
//! level. The owner's preference holds the level across sessions.
use super::{render::icon_button, Viewer};
use crate::ui::style::TabularFigures;
use crate::ui::{
    i18n::{FluentArgs, I18nContext, Message},
    theme::ThemeContext,
};
use gpui::{prelude::*, *};
use oxyde_lib::platform::MAX_VOLUME;

const STEP: u8 = 5;
/// Touchpad pixels per volume step.
const WHEEL_STEP_PX: f32 = 20.0;
/// Level restored by unmuting when nothing was muted in this session.
const UNMUTED: u8 = 50;
const BUBBLE_WIDTH: Rems = rems(2.75);

pub(super) struct Volume {
    /// Percent, `0..=MAX_VOLUME`.
    level: u8,
    /// The level before muting, restored by the same button.
    muted_from: Option<u8>,
    pub(super) dragging: bool,
    hovered: bool,
    track: Bounds<Pixels>,
    /// Touchpad and line fractions not yet worth a step.
    wheel: f32,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: MAX_VOLUME,
            muted_from: None,
            dragging: false,
            hovered: false,
            track: Bounds::default(),
            wheel: 0.0,
        }
    }
}

/// The next 5 % mark up or down, so that any level returns to the grid.
pub(super) fn stepped(level: u8, up: bool) -> u8 {
    let level = level.min(MAX_VOLUME);
    if up {
        ((level / STEP + 1) * STEP).min(MAX_VOLUME)
    } else {
        level.saturating_sub(1) / STEP * STEP
    }
}

/// The 5 % mark nearest to a fraction of the slider.
pub(super) fn level_at(fraction: f32) -> u8 {
    let steps = f32::from(MAX_VOLUME / STEP);
    ((fraction.clamp(0.0, 1.0) * steps).round() as u8 * STEP).min(MAX_VOLUME)
}

/// Volume steps for a vertical wheel event: one per notch, which scrolls one or
/// more lines; touchpads and line fractions add up in `pending` until a step.
pub(super) fn wheel_steps(pending: &mut f32, delta: ScrollDelta) -> i32 {
    let amount = match delta {
        ScrollDelta::Lines(delta) if delta.y.abs() >= 1.0 => {
            *pending = 0.0;
            return delta.y.signum() as i32;
        }
        ScrollDelta::Lines(delta) => delta.y * WHEEL_STEP_PX,
        ScrollDelta::Pixels(delta) => f32::from(delta.y),
    };
    *pending += amount;
    let steps = (*pending / WHEEL_STEP_PX).trunc();
    *pending -= steps * WHEEL_STEP_PX;
    steps as i32
}

impl Viewer {
    pub(super) fn media_volume(&self) -> u8 {
        self.volume.level
    }

    /// The owner's level, at creation and whenever it changes elsewhere.
    pub(crate) fn sync_volume(&mut self, level: u8, cx: &mut Context<Self>) {
        let level = level.min(MAX_VOLUME);
        if self.volume.level != level {
            self.volume.level = level;
            self.volume.muted_from = None;
            self.apply_volume();
            cx.notify();
        }
    }

    fn apply_volume(&self) {
        let Some(media) = &self.media else { return };
        if let Ok(mut command) = media.control.command.lock() {
            if command.volume != self.volume.level {
                command.volume = self.volume.level;
                media.control.wake();
            }
        }
    }

    /// `save` writes the preference; a drag only plays the level until released.
    fn set_volume(&mut self, level: u8, save: bool, cx: &mut Context<Self>) {
        let level = level.min(MAX_VOLUME);
        self.volume.level = level;
        self.volume.muted_from = None;
        self.apply_volume();
        if let Some(owner) = self.owner.upgrade() {
            owner.update(cx, |app, cx| {
                app.config.media_volume = level;
                if save {
                    app.save_preferences(cx);
                }
            });
        }
        cx.notify();
    }

    /// One step up or down, the keyboard's way to the slider.
    pub(super) fn step_volume(&mut self, up: bool, cx: &mut Context<Self>) {
        let level = self.volume.muted_from.unwrap_or(self.volume.level);
        let level = if up {
            level.saturating_add(STEP)
        } else {
            level.saturating_sub(STEP)
        };
        self.set_volume(level, true, cx);
    }

    pub(super) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        match self.volume.muted_from.take() {
            Some(level) => self.set_volume(level, true, cx),
            None if self.volume.level > 0 => {
                let level = self.volume.level;
                self.set_volume(0, true, cx);
                self.volume.muted_from = Some(level);
            }
            None => self.set_volume(UNMUTED, true, cx),
        }
    }

    fn volume_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let track = self.volume.track;
        if track.size.width > px(0.0) {
            let fraction = (position.x - track.origin.x) / track.size.width;
            let level = level_at(fraction);
            if level != self.volume.level {
                self.set_volume(level, false, cx);
            }
        }
    }

    fn end_volume_drag(&mut self, cx: &mut Context<Self>) {
        self.volume.dragging = false;
        self.set_volume(self.volume.level, true, cx);
    }

    /// Mute button and slider, closing the player bar.
    pub(super) fn render_volume(&self, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let level = self.volume.level;
        let fraction = f32::from(level) / f32::from(MAX_VOLUME);
        let (icon, label) = match level {
            0 => ("icons/volume-x.svg", Message::ViewerUnmute),
            level if level < MAX_VOLUME / 2 => ("icons/volume-1.svg", Message::ViewerMute),
            _ => ("icons/volume-2.svg", Message::ViewerMute),
        };
        let handle = cx.entity();
        let slider = div()
            .id("viewer-volume")
            .relative()
            .flex_shrink(1.0)
            .min_w(rems(2.5))
            .w(rems(5.0))
            .h(rems(1.25))
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(rems(0.25))
                    .rounded_full()
                    .bg(theme.scrollbar_track)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(theme.accent),
                    ),
            )
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |_, bounds, window, cx| {
                        handle.update(cx, |this, _| this.volume.track = bounds);
                        let moving = handle.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || !moving.read(cx).volume.dragging {
                                return;
                            }
                            moving.update(cx, |this, cx| {
                                if event.dragging() {
                                    this.volume_at(event.position, cx);
                                } else {
                                    this.end_volume_drag(cx);
                                }
                            });
                        });
                        let release = handle.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && release.read(cx).volume.dragging
                            {
                                release.update(cx, |this, cx| this.end_volume_drag(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.volume.hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.volume.dragging = true;
                    this.volume_at(event.position, cx);
                }),
            )
            .when(self.volume.hovered || self.volume.dragging, |slider| {
                slider.child(self.render_volume_bubble(fraction, cx))
            });
        div()
            .flex()
            .flex_shrink(1.0)
            .min_w_0()
            .items_center()
            .gap(rems(0.25))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let steps = wheel_steps(&mut this.volume.wheel, event.delta);
                if steps != 0 {
                    let mut level = this.volume.level;
                    for _ in 0..steps.unsigned_abs() {
                        level = stepped(level, steps > 0);
                    }
                    this.set_volume(level, true, cx);
                }
            }))
            .child(
                icon_button("viewer-mute", icon, label, true, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            )
            .child(slider)
    }

    /// The level above the slider's fill. It stays inside the bar, whose top
    /// may border a native video surface or the edge of the fullscreen popup.
    fn render_volume_bubble(&self, fraction: f32, cx: &App) -> Deferred {
        use crate::ui::{components::tooltip, scale::rem_pixels};
        let theme = *cx.theme();
        let width = rem_pixels(BUBBLE_WIDTH);
        let track = self.volume.track.size.width;
        // Never past the bar's end padding on the right.
        let left = (track * fraction - width / 2.0)
            .min(track + rem_pixels(rems(0.5)) - width)
            .max(-width / 2.0);
        let mut args = FluentArgs::new();
        args.set("percentage", self.volume.level);
        deferred(
            tooltip::frame(theme)
                .absolute()
                .left(left)
                .bottom(rems(0.8125))
                .w(BUBBLE_WIDTH)
                .py(rems(0.0625))
                .whitespace_nowrap()
                .text_center()
                .text_size(tooltip::DETAIL_SIZE)
                .line_height(relative(1.0))
                .text_color(theme.text)
                .tabular_figures()
                .child(cx.i18n().text_with_args(Message::ViewerVolumeValue, &args)),
        )
        .with_priority(2)
    }
}

#[cfg(test)]
#[path = "tests/volume.rs"]
mod tests;
