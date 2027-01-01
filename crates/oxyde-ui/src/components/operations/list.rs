//! The operations beside the selected one, as the Duplicates window lists its
//! locations: running ones, then finished ones, each under a section title and in a
//! framed box.
use super::detail::{kind, source_summary, state_badge};
use super::{is_final, OperationsPanelView};
use crate::components::scrollbar::{render_scrollbar_with_pointer, ScrollbarAxis};
use crate::elements::progress_bar::checked_progress_bar;
use crate::elements::resize_separator::resize_separator;
use crate::format::format_number;
use crate::i18n::{I18nContext, Message};
use crate::scale::rem_pixels;
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_fs::systems::file_ops::{OpStatus, OperationProgress, OperationSummary};

/// As wide as the Duplicates window's sources.
pub(super) const WIDTH: Rems = rems(17.5);
/// The narrowest list, and the room it leaves the detail at least.
const MIN_WIDTH: Rems = rems(12.0);
const MIN_DETAIL: Rems = rems(28.0);

/// The widest the list gets in a window `viewport` wide.
fn max_list_width(viewport: f32) -> f32 {
    (viewport - rem_pixels(MIN_DETAIL).as_f32()).max(rem_pixels(MIN_WIDTH).as_f32())
}
/// Corners of a section's box.
const BOX_RADIUS: Rems = rems(0.375);

pub(super) fn fraction(progress: &OperationProgress) -> f32 {
    let ratio = if progress.total_bytes > 0 {
        progress.processed_bytes as f64 / progress.total_bytes as f64
    } else if progress.total_files > 0 {
        progress.processed_files as f64 / progress.total_files as f64
    } else if progress.status == OpStatus::Completed {
        1.0
    } else {
        0.0
    };
    ratio.clamp(0.0, 1.0) as f32
}

impl OperationsPanelView {
    /// A section title, as the Duplicates window's: icon, name in capitals, count.
    fn render_section(
        &self,
        icon: &'static str,
        message: Message,
        count: usize,
        first: bool,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_none()
            .when(!first, |title| title.mt(rems(1.25)))
            .mb(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.5))
            .text_size(rems(0.75))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_muted)
            .child(
                svg()
                    .path(icon)
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(theme.text),
            )
            .child(cx.i18n().text(message).to_uppercase())
            .child(
                div()
                    .tabular_figures()
                    .child(format_number(count as u64, cx.i18n().language())),
            )
    }

    /// An operation: its kind and progress or state, its sources, and a bar while it
    /// runs. Selected as a Duplicates location: the selection fill, the name in accent.
    fn render_operation_row(
        &self,
        summary: &OperationSummary,
        first: bool,
        last: bool,
        keyboard: bool,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = &summary.progress;
        let id = progress.id.clone();
        let selected = self.selected.as_deref() == Some(id.as_str());
        let (kind, icon) = kind(&progress.op_type);
        let running = !is_final(&progress.status);
        let fraction = fraction(progress);
        let finalizing = progress.status == OpStatus::Running && fraction >= 1.0;
        let paused = progress.status == OpStatus::Paused;
        let color = if paused {
            theme.text_muted
        } else {
            theme.accent
        };
        let verified = super::verification::verified_fill(&progress.verification, paused, theme);
        // Running: how far it got, or past its last byte what it does; else its
        // state, on its badge, as when it waits for the user.
        let state = if running && !paused && !progress.asking {
            div()
                .flex_none()
                .text_size(rems(0.75))
                .tabular_figures()
                .text_color(theme.text_muted)
                .child(if finalizing {
                    super::verification::short_stage(&progress.verification, cx.i18n())
                } else if progress.preparing {
                    cx.i18n().text(Message::OpsCalculating)
                } else {
                    format!("{}%", (fraction * 100.0).round() as u32).into()
                })
                .into_any_element()
        } else {
            state_badge(
                "operation-row-state",
                &id,
                &progress.status,
                progress.asking,
                &self.app,
                cx,
            )
        };
        let summary_text =
            source_summary(summary.first_source.as_deref(), summary.source_count, cx);
        let chosen = id.clone();
        div()
            .id(SharedString::from(format!("operation-row-{id}")))
            .flex_none()
            .when(first, |row| row.rounded_t(BOX_RADIUS))
            .when(last, |row| row.rounded_b(BOX_RADIUS))
            .when(!last, |row| {
                row.border_b(rems(0.0625)).border_color(theme.border)
            })
            .px(rems(0.75))
            .py(rems(0.625))
            .flex()
            .items_center()
            .gap(rems(0.75))
            .bg(if selected {
                theme.selected
            } else {
                theme.active_background
            })
            .relative()
            // The keyboard's row, outlined while the keyboard holds the list.
            .when(selected && keyboard, |row| {
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .when(first, |outline| outline.rounded_t(BOX_RADIUS))
                        .when(last, |outline| outline.rounded_b(BOX_RADIUS))
                        .border(rems(0.0625))
                        .border_color(theme.accent),
                )
            })
            .hover(move |style| {
                style.bg(if selected {
                    theme.selected
                } else {
                    theme.hover
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.focus(&this.list_focus, cx);
                    this.selected = Some(chosen.clone());
                    cx.notify();
                }),
            )
            .child(
                svg()
                    .path(icon)
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(theme.text),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rems(0.2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.5))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(if selected { theme.accent } else { theme.text })
                                    .child(cx.i18n().text(kind)),
                            )
                            .child(state),
                    )
                    .when_some(summary_text, |column, text| {
                        column.child(
                            div()
                                .truncate()
                                .text_size(rems(0.75))
                                .text_color(theme.text_muted)
                                .child(text),
                        )
                    })
                    .when(running, |column| {
                        column.child(
                            div().pt(rems(0.25)).child(
                                checked_progress_bar(
                                    format!("operation-row-bar-{id}"),
                                    fraction,
                                    color,
                                    verified,
                                    finalizing,
                                    cx,
                                )
                                .h(rems(0.1875)),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The sections and their scrollbar.
    pub(super) fn render_list(
        &self,
        summaries: &[OperationSummary],
        width: f32,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *cx.theme();
        let (running, finished): (Vec<_>, Vec<_>) = summaries
            .iter()
            .rev()
            .partition(|summary| !is_final(&summary.progress.status));
        let mut list = div()
            .id("operations-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .track_focus(&self.list_focus)
            .on_key_down({
                let order: Vec<String> = running
                    .iter()
                    .chain(finished.iter())
                    .map(|summary| summary.progress.id.clone())
                    .collect();
                cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if this.list_key(&event.keystroke, &order, cx) {
                        cx.stop_propagation();
                    }
                })
            })
            .px(rems(1.25))
            .py(rems(0.8))
            .flex()
            .flex_col();
        let sections = [
            ("icons/play.svg", Message::OpsGroupRunning, &running),
            (
                "icons/circle-check.svg",
                Message::OpsGroupFinished,
                &finished,
            ),
        ];
        let mut first = true;
        for (icon, message, group) in sections {
            if group.is_empty() {
                continue;
            }
            list = list.child(self.render_section(icon, message, group.len(), first, theme, cx));
            first = false;
            let count = group.len();
            let rows = group
                .iter()
                .enumerate()
                .map(|(index, summary)| {
                    self.render_operation_row(
                        summary,
                        index == 0,
                        index + 1 == count,
                        keyboard,
                        theme,
                        cx,
                    )
                })
                .collect::<Vec<_>>();
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .rounded(BOX_RADIUS)
                    .border(rems(0.0625))
                    .border_color(theme.border)
                    .children(rows),
            );
        }
        let scroll = self.list_scroll.clone();
        let viewport = scroll.bounds().size.height.as_f32();
        let content = viewport + scroll.max_offset().y.as_f32();
        let entity_id = cx.entity().entity_id();
        let dragging = self
            .scroll_drag
            .as_ref()
            .is_some_and(|(track, _, _)| track.ends_with(super::view::LIST_TRACK));
        div()
            .relative()
            .w(px(width))
            .flex_none()
            .h_full()
            .child(list)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(crate::components::scrollbar::track_width()))
                    .child(render_scrollbar_with_pointer(
                        theme,
                        cx.entity(),
                        ScrollbarAxis::Vertical,
                        viewport.max(1.0),
                        content.max(1.0),
                        -scroll.offset().y.as_f32(),
                        dragging,
                        super::view::LIST_TRACK.into(),
                        None,
                        scroll.clone(),
                        move |this: &mut Self, track, viewport, content, _, cx| {
                            this.scroll_drag = Some((track, viewport, content));
                            cx.notify(entity_id);
                        },
                    )),
            )
    }

    /// The list's width now: as dragged, within what the window leaves the detail.
    pub(super) fn list_display_width(&self, window: &Window) -> f32 {
        let default = rem_pixels(WIDTH).as_f32();
        let max = max_list_width(window.viewport_size().width.as_f32());
        self.list_width
            .map_or(default, |width| width * self.rem_px)
            .clamp(rem_pixels(MIN_WIDTH).as_f32(), max)
    }

    /// Keeps the width in the preferences once a drag or a double click settles it.
    fn save_list_width(&self, cx: &mut Context<Self>) {
        let width = self.list_width;
        let _ = self
            .app
            .update(cx, |app, cx| app.set_operations_list_width(width, cx));
    }

    pub(super) fn finish_list_resize(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.resizing_list) {
            self.save_list_width(cx);
        }
    }

    /// The edge between the list and the detail, a copy of the file chooser's sidebar
    /// edge (itself the main window's): dragged to resize, a double click restores
    /// the default width.
    pub(super) fn render_list_edge(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = self.list_display_width(window);
        let start = move |this: &mut Self, event: &MouseDownEvent, cx: &mut Context<Self>| {
            if event.click_count == 2 {
                this.list_width = None;
                this.save_list_width(cx);
                cx.notify();
                return;
            }
            this.resizing_list = true;
            this.grab_offset = event.position.x.as_f32() - width;
            cx.notify();
        };
        resize_separator("operations-list-edge", Axis::Horizontal)
            .dragging(self.resizing_list)
            .on_press(cx.listener(move |this, event, _, cx| start(this, event, cx)))
    }

    /// The edge's drag, as the file chooser's sidebar.
    /// `viewport`: the window's width, which leaves the detail its minimum.
    pub(super) fn resize_list(
        &mut self,
        event: &MouseMoveEvent,
        viewport: f32,
        cx: &mut Context<Self>,
    ) {
        if !event.dragging() {
            self.finish_list_resize(cx);
            cx.notify();
            return;
        }
        // Kept within bounds as shown, so a drag past them does not linger in the setting.
        let shown = event.position.x.as_f32() - self.grab_offset;
        let width = shown.clamp(rem_pixels(MIN_WIDTH).as_f32(), max_list_width(viewport))
            / self.rem_px.max(1.0);
        if self.list_width != Some(width) {
            self.list_width = Some(width);
            cx.notify();
        }
    }
}

impl OperationsPanelView {
    /// Up, Down, Home and End on the list choose the operation shown, in the list's
    /// order `order`; true when the list took the key.
    fn list_key(
        &mut self,
        keystroke: &Keystroke,
        order: &[String],
        cx: &mut Context<Self>,
    ) -> bool {
        if order.is_empty() || keystroke.modifiers.modified() {
            return false;
        }
        let current = self
            .selected
            .as_ref()
            .and_then(|selected| order.iter().position(|id| id == selected))
            .unwrap_or(0);
        let target = match keystroke.key.as_str() {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(order.len() - 1),
            "home" => 0,
            "end" => order.len() - 1,
            _ => return false,
        };
        self.selected = Some(order[target].clone());
        cx.notify();
        true
    }
}
