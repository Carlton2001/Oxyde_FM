//! A video its device only gives whole (`held_videos`): its picture stands for it at once,
//! until the user plays it, then until it is received. Going through videos reads none.
use super::content::Content;
use super::content_render::explanation;
use super::Viewer;
use crate::held_videos::{picture, Held};
use crate::i18n::{FluentArgs, I18nContext, Message};
use gpui::{prelude::*, *};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The most a picture is enlarged to: the device keeps small ones.
const WIDTH: f32 = 24.0;
const HEIGHT: f32 = 18.0;
/// How long a short video is shown before it plays by itself: one passed over is not read.
const SETTLED: Duration = Duration::from_millis(500);

impl Viewer {
    /// Whether the shown video waits for the user.
    pub(super) fn waits(&self) -> bool {
        self.held.is_some() && !self.asked
    }

    pub(super) fn show_waiting(&mut self, cx: &mut Context<Self>) {
        self.replace_content(Content::Waiting, cx);
        let Some(file) = self.file.clone() else {
            return;
        };
        if self.media_autoplay && self.held.is_some_and(Held::starts_alone) {
            self.starting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLED).await;
                let _ = this.update(cx, |this, cx| {
                    if this.waits() {
                        this.ask(cx);
                    }
                });
            }));
        }
        let (generation, renderer) = (self.generation, cx.svg_renderer());
        let device = crate::portable_previews::on_device(&file.path);
        let (path, stamp) = (file.path.clone(), file.content_stamp.clone());
        // Does not wait behind a picture asked of a device busy with a video.
        let kept = (!device).then(|| {
            crate::preview_jobs::load_cached(move || {
                crate::preview_disk::cached_grid(&path, stamp.as_ref(), Default::default())
            })
        });
        self.poster_loading = Some(cx.spawn(async move |this, cx| {
            let kept = match kept {
                Some(kept) => kept.await.ok(),
                None => None,
            };
            let poster = match kept {
                Some(kept) => crate::held_videos::own(&kept),
                None => crate::preview_jobs::load_portable(move || picture(&file, &renderer)).await,
            };
            let _ = this.update(cx, |this, cx| match poster {
                Ok(poster) if this.generation == generation || this.asked => {
                    this.poster = Some(poster);
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => log::debug!("Device video without picture: {error}"),
            });
        }));
    }

    /// Reads the video that was waiting for it, and plays it, autoplay or not.
    pub(super) fn ask(&mut self, cx: &mut Context<Self>) {
        if self.held == Some(Held::TooLarge) {
            return;
        }
        self.asked = true;
        self.load_current(cx);
        self.resume = Some((0, false));
        cx.notify();
    }

    pub(super) fn drop_poster(&mut self, cx: &mut Context<Self>) {
        (self.poster_loading, self.starting) = (None, None);
        super::content::retire_images(self.poster.take().into_iter().collect(), cx);
    }

    /// Whether the video asked for has not arrived yet. On Windows its copy is awaited first.
    pub(super) fn receives(&self) -> bool {
        self.asked
            && self.held.is_some()
            && self.copy.is_none()
            && self.media.as_ref().is_some_and(|media| {
                media.control.status() == crate::platform::MEDIA_LOADING
                    && media.frame.lock().is_ok_and(|frame| frame.is_none())
            })
    }

    /// The picture of the video, or a dark screen, under `over`: as wide as there is room,
    /// and whole in the place of the video, however low, to `fill` it.
    fn poster(&self, fill: bool, over: impl IntoElement) -> Div {
        let (width, height) = self.poster.as_ref().map_or((16.0, 9.0), |poster| {
            let size = poster.size(0);
            (size.width.0.max(1) as f32, size.height.0.max(1) as f32)
        });
        let scale = (WIDTH / width).min(HEIGHT / height);
        let layer = || div().absolute().inset_0();
        div()
            .relative()
            .w_full()
            .max_w(rems(width * scale))
            .max_h(rems(height * scale))
            .map(|screen| match fill {
                true => screen.h_full(),
                false => screen.aspect_ratio(width / height),
            })
            .bg(rgb(0x000000))
            .children(self.poster.clone().map(|poster| {
                // `img` would impose its ratio on the place it is given.
                let paint = move |bounds, _, window: &mut Window, _: &mut App| {
                    let place = ObjectFit::Contain.get_bounds(bounds, poster.size(0));
                    let _ = window.paint_image(place, place, Corners::default(), poster, 0, false);
                };
                layer().child(canvas(|_, _, _| {}, paint).size_full())
            }))
            .child(layer().flex().items_center().justify_center().child(over))
    }

    pub(super) fn render_waiting(&self, held: Held, cx: &mut Context<Self>) -> AnyElement {
        let playable = held != Held::TooLarge;
        self.open_offered.set(!playable);
        let play = div()
            .id("viewer-ask-video")
            .size(rems(3.5))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(hsla(0.0, 0.0, 0.0, 0.55))
            .border(rems(0.0625))
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .group_hover("viewer-poster", |style| style.bg(hsla(0.0, 0.0, 0.0, 0.78)))
            .child(
                svg()
                    .path("icons/play.svg")
                    .size(rems(1.5))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.95)),
            );
        let why = match held {
            Held::Converted => Some(cx.i18n().text(Message::DeviceConversionAdvice)),
            Held::Long(seconds) => {
                let mut args = FluentArgs::new();
                args.set("seconds", seconds);
                Some(cx.i18n().text_with_args(Message::ViewerVideoWhole, &args))
            }
            Held::Short => None,
            Held::TooLarge => Some(cx.i18n().text(Message::ViewerVideoTooLarge)),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(rems(1.0))
            .py(rems(1.0))
            // Clear of the arrows to the other videos.
            .px(rems(4.0))
            .text_color(crate::theme::ThemeContext::theme(&**cx).text_muted)
            .child(
                self.poster(false, div().when(playable, |over| over.child(play)))
                    .id("viewer-poster")
                    .group("viewer-poster")
                    .on_click(cx.listener(|this, _, _, cx| this.ask(cx))),
            )
            .children(why.map(explanation))
            .when(!playable, |body| body.child(self.open_button(cx)))
            .into_any_element()
    }

    /// The same picture while the device gives the video, which may take long.
    pub(super) fn render_receiving(&self, cx: &App) -> AnyElement {
        let queued = self
            .media
            .as_ref()
            .is_some_and(|media| media.control.queued.load(Ordering::Acquire));
        let text = match (&self.content, queued) {
            (Content::Loading, _) => self.loading_message(cx),
            (_, true) => cx.i18n().text(Message::ViewerVideoQueued),
            (_, false) => cx.i18n().text(Message::ViewerVideoReceiving),
        };
        let notice = div()
            .max_w_full()
            .px(rems(0.75))
            .py(rems(0.375))
            .rounded(rems(0.5))
            .bg(hsla(0.0, 0.0, 0.0, 0.7))
            .text_color(rgb(0xffffff))
            .text_center()
            .child(text);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(self.poster(true, notice))
            .into_any_element()
    }
}
