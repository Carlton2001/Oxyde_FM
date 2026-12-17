//! What the pointer drags in the window: the list's scrollbar and its two separators.
use super::BatchRenameWindow;
use crate::ui::components::scrollbar::{
    drag_scrolled, render_scrollbar_with_pointer, ScrollbarAxis, ScrollbarState,
};
use crate::ui::elements::resize_separator::resize_separator;
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The rules take about a third of the window until the user sets their width, in rems.
const RULES_WIDTH: f32 = 22.0;
const RULES_MIN: f32 = 17.0;
/// What the rules leave the names at least.
const NAMES_MIN: f32 = 21.0;
/// The shares of the names' width the separator stays between.
const SPLIT: std::ops::RangeInclusive<f32> = 0.2..=0.8;

impl ScrollbarState for BatchRenameWindow {
    fn scrollbar_origins(&mut self) -> &mut std::collections::HashMap<String, Point<f32>> {
        &mut self.scrollbar_origins
    }
    fn set_grab_offset(&mut self, offset: f32) {
        self.grab_offset = offset;
    }
}

impl BatchRenameWindow {
    pub(super) fn rules_shown_width(&self) -> f32 {
        let rem = self.rem_px.max(1.0);
        let most = (self.viewport_width - NAMES_MIN * rem).max(RULES_MIN * rem);
        (self.rules_width.unwrap_or(RULES_WIDTH) * rem).clamp(RULES_MIN * rem, most)
    }

    pub(super) fn render_rules_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        resize_separator("batch-rules-edge", Axis::Horizontal)
            .dragging(self.resizing_rules)
            .on_press(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.click_count == 2 {
                    this.rules_width = None;
                    this.save_rules_width(cx);
                }
                this.resizing_rules = true;
                this.rules_grab = event.position.x.as_f32() - this.rules_shown_width();
                cx.notify();
            }))
    }

    pub(super) fn render_names_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        resize_separator("batch-names-edge", Axis::Horizontal)
            .overlap()
            .dragging(self.resizing_split)
            .on_press(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.resizing_split = true;
                cx.notify();
            }))
    }

    fn save_rules_width(&self, cx: &mut Context<Self>) {
        let width = self.rules_width;
        let _ = self.owner.update(cx, |owner, cx| {
            if owner.config.batch_rename_rules_width != width {
                owner.config.batch_rename_rules_width = width;
                owner.save_preferences(cx);
            }
        });
    }

    pub(super) fn drag_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.resizing_rules && !self.resizing_split && self.scroll_drag.is_none() {
            return;
        }
        if !event.dragging() {
            self.drag_ended(cx);
            return;
        }
        if self.resizing_rules {
            let rem = self.rem_px.max(1.0);
            self.rules_width = Some((event.position.x.as_f32() - self.rules_grab) / rem);
            // Kept as shown, so that a drag past the bounds does not linger.
            self.rules_width = Some(self.rules_shown_width() / rem);
        } else if self.resizing_split {
            let names = self.names.get();
            let width = names.size.width.as_f32().max(1.0);
            let share = (event.position.x - names.left()).as_f32() / width;
            self.split = share.clamp(*SPLIT.start(), *SPLIT.end());
        } else {
            self.scroll_to(event.position.y.as_f32());
        }
        cx.notify();
    }

    pub(super) fn drag_ended(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.resizing_rules) {
            self.save_rules_width(cx);
        }
        self.resizing_split = false;
        self.scroll_drag = None;
        cx.notify();
    }

    fn scroll_handle(&self) -> ScrollHandle {
        self.list_scroll.0.borrow().base_handle.clone()
    }

    fn scroll_to(&self, y: f32) {
        let Some((track, viewport, content)) = &self.scroll_drag else {
            return;
        };
        let Some(origin) = self.scrollbar_origins.get(track) else {
            return;
        };
        let along = y - origin.y;
        let scrolled = drag_scrolled(*viewport, *content, *viewport, along, self.grab_offset);
        self.scroll_handle()
            .set_offset(point(px(0.0), px(-scrolled)));
    }

    pub(super) fn render_scrollbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let scroll = self.scroll_handle();
        let viewport = scroll.bounds().size.height.as_f32();
        let rows = crate::ui::scale::rem_pixels(super::table::ROW).as_f32();
        let content = rows * self.visible.len() as f32;
        let window = cx.entity().entity_id();
        div()
            .absolute()
            .inset_0()
            .child(render_scrollbar_with_pointer(
                *cx.theme(),
                cx.entity(),
                ScrollbarAxis::Vertical,
                viewport,
                content,
                -scroll.offset().y.as_f32(),
                self.scroll_drag.is_some(),
                "batch-list".into(),
                None,
                scroll,
                move |this, track, viewport, content, position, cx| {
                    this.scroll_drag = Some((track, viewport, content));
                    this.scroll_to(position.y.as_f32());
                    cx.notify(window);
                },
            ))
            .into_any_element()
    }
}
