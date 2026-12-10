use super::DuplicateWindow;
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::FluentBuilder;
use gpui::*;
use oxyde_lib::commands::duplicates::{cancel_find_duplicates, DuplicateSearchState};
use std::sync::Arc;

/// Whether the window stays open for the folder chooser it asked for, which then comes
/// forward: Windows would destroy the chooser with it.
pub(super) fn keeps_open(
    owner: &WeakEntity<crate::ui::app::OxydeApp>,
    window: &Window,
    cx: &mut App,
) -> bool {
    let id = window.window_handle().window_id();
    crate::ui::app::file_chooser::keeps_open_for_chooser(owner, id, cx)
}

/// Closes the window, its search cancelled, as its close button does; see `keeps_open`.
fn close(
    owner: &WeakEntity<crate::ui::app::OxydeApp>,
    cancellation: &Arc<DuplicateSearchState>,
    window: &mut Window,
    cx: &mut App,
) {
    if keeps_open(owner, window, cx) {
        return;
    }
    cancel_find_duplicates(cancellation);
    window.remove_window();
}

impl DuplicateWindow {
    /// Escape stops a running search, else closes the window. The filter empties
    /// itself first while it holds text.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running {
            cancel_find_duplicates(&self.cancellation);
            cx.notify();
        } else {
            close(&self.owner, &self.cancellation, window, cx);
        }
    }

    pub(super) fn button(id: impl Into<ElementId>, label: SharedString, cx: &App) -> Stateful<Div> {
        crate::ui::components::tool_window::action_button(id, label, false, cx)
    }
}

impl DuplicateWindow {
    /// The results' filter, disabled while there are none to filter.
    fn render_filter(&self, window: &Window, cx: &App) -> Div {
        use crate::ui::components::input::{
            control_frame, field_frame, field_icon, FieldEdge, FIELD_PADDING,
        };
        let theme = *cx.theme();
        let icon = field_icon("icons/search.svg", FieldEdge::Leading, &theme);
        if self.groups.is_empty() {
            let shown = self.filter.read(cx).content().to_string();
            let placeholder = shown.is_empty();
            return control_frame(false, cx)
                .flex_1()
                .opacity(0.5)
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(FIELD_PADDING)
                        .truncate()
                        .when(placeholder, |text| text.text_color(theme.text_muted))
                        .child(if placeholder {
                            cx.i18n().text(Message::DuplicateFilter).to_string()
                        } else {
                            shown
                        }),
                );
        }
        field_frame(&self.filter, window, cx)
            .flex_1()
            .child(icon)
            .child(div().flex_1().min_w_0().h_full().child(self.filter.clone()))
    }
}

impl Render for DuplicateWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        window.set_window_title(cx.i18n().text(Message::ToolDuplicates).as_ref());
        let system_icons = self
            .owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).use_system_icons());
        if let Some(owner) = self.owner.upgrade() {
            window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        }
        self.rem_px = window.rem_size().as_f32();
        self.viewport_width = window.viewport_size().width.as_f32();
        let placeholder = cx.i18n().text(Message::DuplicateFilter);
        self.filter
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        let sidebar = self.render_sources(theme, window, cx);
        let mut args = FluentArgs::new();
        // Counts follow the filter, like the cards below them.
        let group_count = self.filtered.len();
        args.set("groups", group_count as i64);
        args.set(
            "group_count",
            crate::ui::format::format_number(group_count as u64, cx.i18n().language()),
        );
        let file_count = self.result_rows.file_count;
        args.set("file_count", file_count as i64);
        args.set(
            "file_number",
            crate::ui::format::format_number(file_count as u64, cx.i18n().language()),
        );
        let results = self.render_results(theme, system_icons, cx);
        let can_search =
            !self.running && self.locations.has_selection() && self.options.iter().any(|v| *v);
        let root =
            div()
                .id("duplicate-window")
                .child(crate::ui::components::tool_window::pointer_drag(
                    cx.entity(),
                    |this, event, cx| {
                        this.move_scrollbar(event, cx);
                        this.resize_sources(event, cx);
                    },
                    |this, cx| {
                        this.scroll_drag = None;
                        this.finish_sources_resize(cx);
                        cx.notify();
                    },
                ))
                .track_focus(&self.focus)
                .tab_group()
                .tab_stop(false)
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "tab" => {
                            if event.keystroke.modifiers.shift {
                                window.focus_prev(cx);
                            } else {
                                window.focus_next(cx);
                            }
                            cx.stop_propagation();
                        }
                        "escape" => {
                            this.escape(window, cx);
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if this.focus.is_focused(window) && event.keystroke.key == "enter" {
                        this.search(cx);
                        cx.stop_propagation();
                    }
                }))
                .size_full()
                .flex()
                .flex_col()
                .bg(theme.active_background)
                .text_color(theme.text)
                .font_family("Inter")
                .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
                .text_size(rems(0.8125))
                .line_height(relative(1.25))
                .child(crate::ui::components::tool_window::header_with_actions(
                    "icons/copy.svg",
                    cx.i18n().text(Message::ToolDuplicates),
                    window,
                    true,
                    cx,
                    self.render_title_actions(cx),
                    {
                        let (owner, cancellation) = (self.owner.clone(), self.cancellation.clone());
                        move |window, cx| close(&owner, &cancellation, window, cx)
                    },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(
                            div()
                                .relative()
                                .w(px(self.sources_display_width()))
                                .flex_none()
                                .min_h_0()
                                .child(sidebar)
                                .child(self.render_scrollbar(
                                    self.sources_scroll.clone(),
                                    "duplicate-sources",
                                    cx,
                                )),
                        )
                        .child(self.render_sources_edge(cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .p(rems(1.0))
                                        .border_b(rems(0.0625))
                                        .border_color(theme.border)
                                        .flex()
                                        .items_center()
                                        .gap(rems(1.0))
                                        .child(self.render_filter(window, cx))
                                        .child(
                                            div()
                                                .flex_none()
                                                .flex()
                                                .flex_col()
                                                .items_end()
                                                .gap(rems(0.1))
                                                .child(div().child(cx.i18n().text_with_args(
                                                    Message::DuplicateGroups,
                                                    &args,
                                                )))
                                                .child(div().text_color(theme.text_muted).child(
                                                    cx.i18n().text_with_args(
                                                        Message::DuplicateFiles,
                                                        &args,
                                                    ),
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .relative()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_h_0()
                                        .child(results)
                                        .child(self.render_scrollbar(
                                            self.results_scroll.clone(),
                                            "duplicate-results",
                                            cx,
                                        )),
                                ),
                        ),
                )
                .child(
                    crate::ui::components::tool_window::footer(cx)
                        .child(
                            // Cancel stops a running search; otherwise the button closes the window.
                            Self::button(
                                "duplicate-cancel",
                                cx.i18n().text(if self.running {
                                    Message::Cancel
                                } else {
                                    Message::Close
                                }),
                                cx,
                            )
                            .on_click(cx.listener(|this, _, w, cx| {
                                if this.running {
                                    cancel_find_duplicates(&this.cancellation);
                                    cx.notify();
                                } else {
                                    close(&this.owner, &this.cancellation, w, cx);
                                }
                            })),
                        )
                        .child(
                            crate::ui::elements::button::action(
                                crate::ui::elements::button::button_style(
                                    div().id("duplicate-search"),
                                    theme,
                                    crate::ui::elements::button::ButtonVariant::Primary,
                                    can_search,
                                ),
                            )
                            .tab_index(0)
                            .child(svg().path("icons/search.svg").size(rems(0.875)).text_color(
                                if can_search {
                                    theme.text_on_accent
                                } else {
                                    theme.icon_disabled
                                },
                            ))
                            .child(cx.i18n().text(Message::AdvancedSearch))
                            .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
                        ),
                );
        crate::ui::components::client_decorations::frame(root, theme.border, window, cx)
    }
}
