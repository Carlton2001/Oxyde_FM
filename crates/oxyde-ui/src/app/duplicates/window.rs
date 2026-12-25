use super::DuplicateWindow;
use crate::components::dialog;
use crate::elements::button::ButtonVariant;
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::*;

/// The criteria's width beside the locations, which take the rest.
const CRITERIA_WIDTH: Rems = rems(16.5);

/// Whether the window stays open for the folder chooser it asked for, which then comes
/// forward: Windows would destroy the chooser with it.
pub(super) fn keeps_open(
    owner: &WeakEntity<crate::app::OxydeApp>,
    window: &Window,
    cx: &mut App,
) -> bool {
    let id = window.window_handle().window_id();
    crate::app::file_chooser::keeps_open_for_chooser(owner, id, cx)
}

/// Closes the window, as its close button does; see `keeps_open`.
fn close(owner: &WeakEntity<crate::app::OxydeApp>, window: &mut Window, cx: &mut App) {
    if !keeps_open(owner, window, cx) {
        window.remove_window();
    }
}

impl DuplicateWindow {
    fn can_search(&self) -> bool {
        self.locations.has_selection() && self.criteria.compares()
    }

    /// Lists the duplicates in a tab of the main window, which comes forward, and closes
    /// this one: the tab's Modify opens it again on the same search.
    fn search(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.can_search() || keeps_open(&self.owner, window, cx) {
            return;
        }
        let roots = self.locations.selected_paths();
        let options = self.criteria.options();
        let (owner, this) = (self.owner.clone(), window.window_handle());
        cx.defer(move |cx| {
            let _ = owner.update(cx, |owner, cx| owner.show_duplicates(roots, options, cx));
            // After the main window came forward: closing the window in front first could
            // let another application's come instead.
            cx.defer(move |cx| {
                let _ = this.update(cx, |_, window, _| window.remove_window());
            });
        });
    }
}

impl Render for DuplicateWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        window.set_window_title(cx.i18n().text(Message::ToolDuplicates).as_ref());
        if let Some(owner) = self.owner.upgrade() {
            window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        }
        let locations = self.render_sources(theme, window, cx);
        let criteria = self.render_criteria(theme, window, cx);
        let (closing, search) = (self.owner.clone(), cx.entity().downgrade());
        let root = div()
            .id("duplicate-window")
            .child(crate::components::tool_window::pointer_drag(
                cx.entity(),
                |this, event, cx| this.move_scrollbar(event, cx),
                |this, cx| {
                    this.scroll_drag = None;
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
                        close(&this.owner, window, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.focus.is_focused(window) && event.keystroke.key == "enter" {
                    this.search(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.active_background)
            .text_color(theme.text)
            .font_family("Inter")
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .text_size(rems(0.8125))
            .line_height(relative(1.25))
            .child(crate::components::tool_window::header(
                "icons/files.svg",
                cx.i18n().text(Message::ToolDuplicates),
                window,
                true,
                cx,
                {
                    let owner = self.owner.clone();
                    move |window, cx| close(&owner, window, cx)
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
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(locations)
                            .child(self.render_scrollbar(
                                self.sources_scroll.clone(),
                                "duplicate-sources",
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .w(CRITERIA_WIDTH)
                            .flex_none()
                            .border_l(rems(0.0625))
                            .border_color(theme.border)
                            .px(rems(1.25))
                            .py(rems(0.8))
                            .child(criteria),
                    ),
            )
            .child(
                dialog::button_row(
                    crate::components::tool_window::footer(cx),
                    self.footer_focus.to_vec(),
                )
                .child(
                    dialog::button(
                        "duplicate-close",
                        cx.i18n().text(Message::Close),
                        ButtonVariant::Secondary,
                    )
                    .focus(&self.footer_focus[0])
                    .on_press(move |window, cx| close(&closing, window, cx)),
                )
                .child(
                    dialog::button(
                        "duplicate-search",
                        cx.i18n().text(Message::AdvancedSearch),
                        ButtonVariant::Primary,
                    )
                    .icon("icons/search.svg")
                    .focus(&self.footer_focus[1])
                    .enabled(self.can_search())
                    .on_press(move |window, cx| {
                        let _ = search.update(cx, |this, cx| this.search(window, cx));
                    }),
                ),
            );
        crate::components::client_decorations::frame(root, theme.border, window, cx)
    }
}
