//! The edge between the locations and the results: dragged to resize, a double click
//! fits the locations to their widest row, as the main window's sidebar edge does.

use super::DuplicateWindow;
use crate::ui::components::sidebar::measure::LabelWidths;
use crate::ui::elements::resize_separator::resize_separator;
use crate::ui::i18n::{I18nContext, Message};
use gpui::*;

/// The locations' width until the user sets one.
const DEFAULT_WIDTH: f32 = 17.5;
/// The narrowest locations, and the room they leave the results at least.
const MIN_WIDTH: f32 = 12.0;
const MIN_RESULTS: f32 = 22.0;

/// Room around a location's text, in rems: the row's padding, checkbox, icon and gaps,
/// the frame's border, and the sidebar's padding and edge.
const ROW_CHROME: f32 = 0.75 * 2.0 + 1.0 + 0.625 + 0.875 + 0.625 + 0.0625 * 2.0 + 1.25 * 2.0;
/// A folder's row adds its remove button.
const REMOVE_CHROME: f32 = 0.625 + 1.5;
/// Text sizes relative to the window's 0.8125 rem, which `LabelWidths` measures.
const PATH_SCALE: f32 = 0.75 / 0.8125;
const BADGE_SCALE: f32 = 0.625 / 0.8125;
const SECTION_SCALE: f32 = 0.6875 / 0.8125;

impl DuplicateWindow {
    /// The locations' width in pixels: as set, within what the window leaves the results.
    pub(super) fn sources_display_width(&self) -> f32 {
        let rem = self.rem_px.max(1.0);
        let max = (self.viewport_width - MIN_RESULTS * rem).max(MIN_WIDTH * rem);
        (self.sources_width.unwrap_or(DEFAULT_WIDTH) * rem).clamp(MIN_WIDTH * rem, max)
    }

    pub(super) fn render_sources_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        resize_separator("duplicate-sources-edge", Axis::Horizontal)
            .dragging(self.resizing_sources)
            .on_press(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.click_count == 2 {
                    this.fit_sources(window, cx);
                }
                this.resizing_sources = true;
                this.sources_grab = event.position.x.as_f32() - this.sources_display_width();
                cx.notify();
            }))
    }

    pub(super) fn resize_sources(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.resizing_sources {
            return;
        }
        if !event.dragging() {
            self.finish_sources_resize(cx);
            return;
        }
        let rem = self.rem_px.max(1.0);
        // Kept within bounds as shown, so a drag past them does not linger in the setting.
        let max = (self.viewport_width - MIN_RESULTS * rem).max(MIN_WIDTH * rem);
        let width =
            (event.position.x.as_f32() - self.sources_grab).clamp(MIN_WIDTH * rem, max) / rem;
        if self.sources_width != Some(width) {
            self.sources_width = Some(width);
            cx.notify();
        }
    }

    pub(super) fn finish_sources_resize(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.resizing_sources) {
            self.save_sources_width(cx);
            cx.notify();
        }
    }

    fn save_sources_width(&self, cx: &mut Context<Self>) {
        let width = self.sources_width;
        let _ = self.owner.update(cx, |owner, cx| {
            if owner.config.duplicate_search_sidebar_width != width {
                owner.config.duplicate_search_sidebar_width = width;
                owner.save_preferences(cx);
            }
        });
    }

    /// Widens or narrows the locations to show their widest row whole.
    fn fit_sources(&mut self, window: &Window, cx: &mut Context<Self>) {
        let rem = self.rem_px.max(1.0);
        let mut labels = LabelWidths::new(window);
        let i18n = cx.i18n();
        let badges = |labels: &mut LabelWidths, disk: &str| {
            let (media, physical) = disk.split_once("  ").unwrap_or((disk, ""));
            let media = if media.contains("SSD") {
                "SSD"
            } else if media.contains("HDD") {
                "HDD"
            } else {
                media
            };
            [media.to_string(), physical.to_uppercase()]
                .iter()
                .filter(|text| !text.is_empty())
                .map(|text| labels.width(text) * BADGE_SCALE + 0.7 * rem)
                .sum::<f32>()
                + 0.375 * rem
        };
        let mut widest = 0.0_f32;
        for location in self.locations.folders() {
            let path = oxyde_core::utils::path_text::display(&location.path);
            let text = labels
                .width(&location.name())
                .max(labels.width(&path) * PATH_SCALE)
                .max(badges(&mut labels, &location.disk));
            widest = widest.max(text + (ROW_CHROME + REMOVE_CHROME) * rem);
        }
        for location in self.locations.drives() {
            let text = labels
                .width(&location.name())
                .max(badges(&mut labels, &location.disk));
            widest = widest.max(text + ROW_CHROME * rem);
        }
        for message in [Message::DuplicateLocations, Message::DuplicateSettings] {
            let title = i18n.text(message).to_uppercase();
            widest = widest.max(labels.width(&title) * SECTION_SCALE + (0.8125 + 0.5 + 2.5) * rem);
        }
        if widest <= 0.0 {
            return;
        }
        let max = (self.viewport_width - MIN_RESULTS * rem).max(MIN_WIDTH * rem);
        self.sources_width = Some(widest.clamp(MIN_WIDTH * rem, max) / rem);
        self.save_sources_width(cx);
        cx.notify();
    }
}
