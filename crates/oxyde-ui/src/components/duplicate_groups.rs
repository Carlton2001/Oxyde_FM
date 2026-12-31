//! What a duplicates tab shows instead of a folder: the table of groups under its filters,
//! then the copies of the selected group in the ordinary file list, each under its title.
mod copies_header;
mod groups_header;
mod lost_files;
mod table;

pub(crate) use table::content_width;

use crate::app::duplicate_tab::GroupsView;
use crate::app::{DragTarget, OxydeApp};
use crate::components::dialog::button;
use crate::components::file_list::render_file_list;
use crate::components::results_bar::ResultsBar;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::button::ButtonVariant;
use crate::elements::resize_separator::resize_separator;
use crate::i18n::{I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use crate::workspace::TabState;
use gpui::prelude::*;
use gpui::*;

/// The duplicates tab being drawn, for its parts to share.
struct Shell<'a> {
    app: &'a OxydeApp,
    tab: &'a TabState,
    view: &'a GroupsView,
    pane_id: &'a str,
    handle: Entity<OxydeApp>,
}

impl Shell<'_> {
    /// A press on `part` gives the keyboard to the groups, unless a field in it took it.
    fn takes_keyboard<E: InteractiveElement>(&self, part: E) -> E {
        let (handle, pane) = (self.handle.clone(), self.pane_id.to_owned());
        part.on_any_mouse_down(move |_, window, cx| {
            handle.update(cx, |this, cx| {
                this.activate_pane(&pane, cx);
                if !window.default_prevented() {
                    window.focus(&this.regions.groups, cx);
                    window.prevent_default();
                }
            });
        })
    }

    fn is_active_pane(&self) -> bool {
        self.app.state.active_pane_id == self.pane_id
    }

    fn background(&self, theme: &OxydeTheme) -> Hsla {
        if self.is_active_pane() {
            theme.active_background
        } else {
            theme.background
        }
    }

    fn id(&self, part: &str) -> SharedString {
        SharedString::from(format!("duplicates-{part}-{}", self.pane_id))
    }

    /// The strip that says what the list under it holds. A narrow pane shortens the details
    /// first.
    fn title(
        &self,
        part: &str,
        title: SharedString,
        details: Option<SharedString>,
        theme: &OxydeTheme,
    ) -> Div {
        let text = |part: String, text: SharedString| {
            div()
                .id(self.id(&part))
                .min_w_0()
                .truncate()
                .tabular_figures()
                .fixed_tooltip(Tooltip::text(text.clone()))
                .child(text)
        };
        self.takes_keyboard(div())
            .flex_none()
            .h(crate::style::STATUS_BAR_HEIGHT)
            .flex()
            .items_center()
            .gap(rems(0.75))
            .px(rems(1.0))
            .bg(theme.surface)
            .border_b(rems(0.0625))
            .border_color(theme.border)
            .text_size(rems(0.8125))
            .text_color(theme.text_muted)
            .child(
                text(part.to_owned(), title)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text),
            )
            .children(
                details.map(|details| text(format!("{part}-details"), details).flex_shrink(100.0)),
            )
    }
}

pub(crate) fn render(
    app: &OxydeApp,
    pane_id: &str,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let tab = app.state.find_pane(pane_id).expect("pane").active_tab();
    let body = div().flex_1().min_h_0().flex().flex_col();
    let Some(view) = tab.duplicate_groups() else {
        // Searching, or nothing found: the list says so.
        return body
            .child(render_file_list(
                app,
                pane_id.to_owned(),
                handle,
                window,
                cx,
            ))
            .into_any_element();
    };
    let shell = Shell {
        app,
        tab,
        view,
        pane_id,
        handle: handle.clone(),
    };
    let body = body
        // The keyboard's stop, out of the pointer's way: a press on a part of the table
        // gives it, one on its fields does not.
        .when(shell.is_active_pane(), |body| {
            body.child(div().absolute().size_0().track_focus(&app.regions.groups))
        })
        .children(
            ResultsBar::new(
                app,
                tab,
                pane_id,
                handle.clone(),
                app.regions.groups.clone(),
            )
            .map(|bar| bar.render(cx)),
        )
        .child(groups_header::render(&shell, cx));
    let explanation = lost_files::explanation(&shell, cx);
    if view.shown.groups.is_empty() {
        // The last group shown was lost, or the filters hide them all.
        return match explanation {
            Some(explanation) => body
                .children(copies_header::render(&shell, cx))
                .child(explanation),
            None => body.child(nothing_shown(&shell, cx)),
        }
        .into_any_element();
    }
    let dragging = matches!(&app.drag_target,
        Some(DragTarget::DuplicatesResize { pane_id: dragged }) if dragged == pane_id);
    let area = view.area.clone();
    let (resize, resized_pane, tab_id) = (handle.clone(), pane_id.to_owned(), tab.id.clone());
    body.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |bounds, _, _| {
                        area.set((bounds.origin.y.as_f32(), bounds.size.height.as_f32()))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                shell
                    .takes_keyboard(table::render(&shell, window, cx))
                    .flex_none()
                    .flex_basis(relative(view.share)),
            )
            .child(
                resize_separator(shell.id("resize"), Axis::Vertical)
                    .overlap()
                    .dragging(dragging)
                    .on_press(move |event, _, cx| {
                        resize.update(cx, |this, cx| {
                            // A double click shares the height again, then a drag goes on
                            // from there.
                            if event.click_count == 2 {
                                this.share_duplicate_groups(&tab_id);
                            }
                            this.grab_offset = event.position.y.as_f32()
                                - this.duplicate_groups_edge(&tab_id).unwrap_or_default();
                            this.drag_target = Some(DragTarget::DuplicatesResize {
                                pane_id: resized_pane.clone(),
                            });
                            cx.notify();
                        });
                    }),
            )
            .children(copies_header::render(&shell, cx))
            .children(lost_files::notice(&shell, cx))
            .map(|half| match explanation {
                Some(explanation) => half.child(explanation),
                None => half.child(render_file_list(
                    app,
                    pane_id.to_owned(),
                    handle,
                    window,
                    cx,
                )),
            }),
    )
    .into_any_element()
}

/// The filters hide every group: what to say, and the way back.
fn nothing_shown(shell: &Shell, cx: &App) -> impl IntoElement {
    let theme = *cx.theme();
    let (handle, tab_id) = (shell.handle.clone(), shell.tab.id.clone());
    shell
        .takes_keyboard(div())
        .flex_1()
        .min_h_0()
        .pt(rems(2.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(rems(0.75))
        .bg(shell.background(&theme))
        .text_size(rems(0.8125))
        .text_color(theme.text_muted)
        .child(cx.i18n().text(Message::EmptyFiltered))
        .when(shell.tab.filters_duplicates(), |empty| {
            empty.child(
                button(
                    shell.id("empty-clear"),
                    cx.i18n().text(Message::FilterClearAll),
                    ButtonVariant::Secondary,
                )
                .on_press(move |_, cx| {
                    handle.update(cx, |this, cx| this.clear_duplicate_filters(&tab_id, cx))
                }),
            )
        })
}
