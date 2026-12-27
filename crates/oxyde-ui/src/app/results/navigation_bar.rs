//! What the navigation bar of a search holds in place of a path: what was searched and where,
//! and the ways to stop, change or leave that search.
use super::OxydeApp;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, separator};
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use crate::workspace::TabState;
use gpui::prelude::*;
use gpui::*;

/// The width of a pane from which the controls of a search have their words, all at once, and
/// still leave its room to what was searched.
const CONTROLS_WORDED_FROM: f32 = 720.0;

/// What a search looked for, as its navigation bar reads.
pub(in crate::app) struct SearchSummary {
    pub(in crate::app) icon: &'static str,
    pub(in crate::app) title: SharedString,
    /// The criteria the title leaves out, told where there is room.
    pub(in crate::app) details: String,
    /// All of it, on lines of its own.
    pub(in crate::app) tooltip: String,
    /// What the results lack, and why.
    pub(in crate::app) warning: Option<(SharedString, String)>,
}

impl TabState {
    fn is_searching(&self) -> bool {
        if self.is_duplicates() {
            self.is_searching_duplicates()
        } else {
            self.quick_search
                .as_ref()
                .is_some_and(|search| search.running)
        }
    }
}

impl OxydeApp {
    /// What the search shown in `pane_id` looked for, then what its results lack. A
    /// title, not a path: a press only makes its pane the active one, and edits nothing.
    pub(crate) fn render_search_location(
        &self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let worded = self.words_bars(pane_id);
        let SearchSummary {
            icon,
            title,
            details,
            tooltip,
            warning,
        } = if tab.is_duplicates() {
            tab.duplicates_summary(worded, cx.i18n())
        } else {
            tab.search_summary(worded, cx.i18n(), crate::format::date_format(cx))
        };
        // The duplicates' progress is told in the place of their list.
        let details = if !tab.is_duplicates() && tab.is_searching() {
            cx.i18n().text(Message::QuickSearchRunning)
        } else {
            details.into()
        };
        let id = |part: &str| SharedString::from(format!("search-{part}-{}", tab.id));
        let text = |part: &str, text: SharedString| {
            div()
                .id(id(part))
                .min_w_0()
                .truncate()
                .fixed_tooltip(Tooltip::text(tooltip.clone()))
                .child(text)
        };
        let (handle, pane) = (cx.entity(), pane_id.to_owned());
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                handle.update(cx, |this, cx| {
                    this.activate_pane(&pane, cx);
                    cx.notify();
                });
            })
            .child(bar_button::icon(icon, theme.text_muted))
            .child(
                text("title", title)
                    // As a breadcrumb's last segment after its icon.
                    .ml(rems(0.875))
                    .text_color(theme.text),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(rems(1.5))
                    .h_full()
                    .flex()
                    .items_center()
                    // In the room left by the rest: it never shortens what was searched.
                    .when(worded && !details.is_empty(), |blank| {
                        blank.child(
                            text("details", details)
                                .mx(rems(0.75))
                                .text_color(theme.text_muted),
                        )
                    }),
            )
            .when_some(warning, |bar, (label, detail)| {
                let warning = div().id(id("warning")).fixed_tooltip(Tooltip::text(detail));
                bar.child(if worded {
                    warning
                        .min_w_0()
                        // Shortened before what was searched: a pixel less cuts a word there.
                        .flex_shrink(10_000.0)
                        .truncate()
                        .text_color(theme.warning_text)
                        .child(label)
                } else {
                    warning.flex_none().child(bar_button::icon(
                        "icons/triangle-exclamation-point.svg",
                        theme.warning_text,
                    ))
                })
            })
            .into_any_element()
    }

    /// The end of the bar: Stop while the search runs, "Show all" where the limit cut it, Modify,
    /// then the way back to the folder searched, which the duplicates have not: they are in a tab
    /// of their own.
    pub(crate) fn render_search_controls(
        &self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let id = tab.id.clone();
        let duplicates = tab.is_duplicates();
        let searching = tab.is_searching();
        let limited = !duplicates
            && tab
                .quick_search
                .as_ref()
                .is_some_and(|search| search.limited);
        let worded = self.pane_spans(pane_id, CONTROLS_WORDED_FROM);
        let control = |part: &str| {
            let cell = bar_button::cell(
                SharedString::from(format!("search-{part}-{id}")),
                crate::style::NAV_BAR_HEIGHT,
            );
            bar_button::fill(cell, true, false, theme)
        };
        let handle = cx.entity();
        let (stop, stop_id) = (handle.clone(), id.clone());
        let (all, all_id) = (handle.clone(), id.clone());
        let (edit, edit_pane, edit_id) = (handle.clone(), pane_id.to_owned(), id.clone());
        let (close, close_id) = (handle, id.clone());
        let edit_label = i18n.text(Message::ResultsEdit);
        div()
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .child(separator::vertical(theme.border).mr_0())
            .when(searching, |bar| {
                bar.child(
                    bar_button::labelled(control("stop"), rems(0.375))
                        .child(i18n.text(Message::ResultsStop))
                        .on_click(move |event, window, cx| {
                            // The end of a double click on "Show all", whose place this takes.
                            if event.click_count() > 1 {
                                return;
                            }
                            stop.update(cx, |this, cx| {
                                this.stop_search(&stop_id, cx);
                                this.leave_quick_search(&stop_id, window, cx);
                                window.focus(&this.focus_handle, cx);
                            });
                        }),
                )
            })
            .when(limited, |bar| {
                bar.child(
                    bar_button::labelled(control("all"), rems(0.375))
                        .fixed_tooltip(Tooltip::text(i18n.text(Message::ResultsShowAllDescription)))
                        .child(i18n.text(Message::ResultsShowAll))
                        .on_click(move |_, window, cx| {
                            all.update(cx, |this, cx| {
                                this.leave_quick_search(&all_id, window, cx);
                                this.show_all_results(&all_id, cx);
                            });
                        }),
                )
            })
            // The criteria windows belong to the main window.
            .when(self.chooser.is_none(), |bar| {
                bar.child(
                    control("edit")
                        .map(|button| {
                            if worded {
                                bar_button::labelled(button, rems(0.375))
                            } else {
                                button.fixed_tooltip(Tooltip::text(edit_label.clone()))
                            }
                        })
                        .child(bar_button::icon("icons/sliders-horizontal.svg", theme.text))
                        .when(worded, |button| button.child(edit_label))
                        .on_click(move |_, window, cx| {
                            edit.update(cx, |this, cx| {
                                this.leave_quick_search(&edit_id, window, cx);
                                this.edit_search(&edit_pane, &edit_id, window, cx)
                            });
                        }),
                )
            })
            .when(!duplicates, |bar| {
                bar.child(
                    control("close")
                        .when(worded, |button| bar_button::labelled(button, rems(0.375)))
                        .fixed_tooltip(Tooltip::with_shortcut(
                            i18n.text(Message::QuickSearchClose),
                            Some(crate::shortcuts::Command::EndSearch.label(i18n).into()),
                        ))
                        .child(bar_button::icon("icons/x.svg", theme.text))
                        .when(worded, |button| button.child(i18n.text(Message::Close)))
                        .on_click(move |_, window, cx| {
                            close.update(cx, |this, cx| {
                                this.clear_quick_search(&close_id, cx);
                                window.focus(&this.focus_handle, cx);
                            });
                        }),
                )
            })
            .into_any_element()
    }
}
