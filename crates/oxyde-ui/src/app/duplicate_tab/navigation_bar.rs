//! What the navigation bar of a duplicates tab holds in place of a path: where they were
//! searched, and the way to stop or change that search.
use super::folders::location_name;
use super::{parse_duplicates_path, OxydeApp, Stage};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, separator};
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::scale::logical;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// Under this width, a pane's bar leaves room to the names of the folders: icons say the rest.
const WORDED_FROM: f32 = 560.0;

fn unreadable_text(unreadable: usize, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("count", unreadable);
    args.set("number", format_number(unreadable as u64, i18n.language()));
    i18n.text_with_args(Message::DuplicateUnreadable, &args)
}

/// « Duplicates in Photos, Music », or the names alone, and the whole paths on lines of
/// their own.
fn searched(roots: &[String], worded: bool, i18n: &I18n) -> (SharedString, String) {
    let shown = |paths: Vec<String>, between: &str| {
        paths
            .iter()
            .map(|path| oxyde_core::utils::path_text::display(path))
            .collect::<Vec<_>>()
            .join(between)
    };
    let names = shown(roots.iter().map(|root| location_name(root)).collect(), ", ");
    let text = if worded {
        let mut args = FluentArgs::new();
        args.set("folders", names);
        i18n.text_with_args(Message::DuplicateSearchedIn, &args)
    } else {
        names.into()
    };
    (text, shown(roots.to_vec(), "\n"))
}

impl OxydeApp {
    fn words_duplicates_bar(&self, pane_id: &str) -> bool {
        self.pane_sizes
            .get(pane_id)
            .is_none_or(|size| size.width >= logical(WORDED_FROM))
    }

    /// Where the duplicates were searched, and how many files could not be read there. A
    /// press on the blank between them types a path, as after a folder's.
    pub(crate) fn render_duplicates_location(
        &self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let roots = parse_duplicates_path(&tab.path)
            .map(|(roots, _)| roots)
            .unwrap_or_default();
        let worded = self.words_duplicates_bar(pane_id);
        let (text, places) = searched(&roots, worded, cx.i18n());
        let unreadable = match tab.shown_duplicates().map(|results| &results.stage) {
            Some(Stage::Found { unreadable, .. }) if *unreadable > 0 => {
                Some(unreadable_text(*unreadable, cx.i18n()))
            }
            _ => None,
        };
        let (handle, pane) = (cx.entity(), pane_id.to_owned());
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(bar_button::icon("icons/files.svg", theme.text_muted))
            .child(
                div()
                    .id(SharedString::from(format!("duplicate-roots-{}", tab.id)))
                    // As a breadcrumb's last segment after its icon.
                    .ml(rems(0.875))
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text)
                    .fixed_tooltip(Tooltip::text(places))
                    .child(text),
            )
            .child(
                div()
                    .id("duplicate-path-blank")
                    .flex_1()
                    .min_w(rems(1.5))
                    .h_full()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        handle.update(cx, |this, cx| {
                            this.begin_breadcrumb_edit(pane.clone(), window, cx);
                        });
                    }),
            )
            .when_some(unreadable, |bar, text| {
                let warning = div()
                    .id(SharedString::from(format!(
                        "duplicate-unreadable-{}",
                        tab.id
                    )))
                    .fixed_tooltip(Tooltip::text(text.clone()));
                bar.child(if worded {
                    warning
                        .min_w_0()
                        .truncate()
                        .text_color(theme.warning_text)
                        .child(text)
                } else {
                    warning.flex_none().child(bar_button::icon(
                        "icons/triangle-exclamation-point.svg",
                        theme.warning_text,
                    ))
                })
            })
            .into_any_element()
    }

    /// The end of the bar: Stop while the search runs, then Modify.
    pub(crate) fn render_duplicates_controls(
        &self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let id = tab.id.clone();
        let searching = matches!(
            tab.shown_duplicates().map(|results| &results.stage),
            Some(Stage::Searching(_))
        );
        let worded = self.words_duplicates_bar(pane_id);
        let control = |part: &str| {
            let cell = bar_button::cell(
                SharedString::from(format!("duplicate-{part}-{id}")),
                crate::style::NAV_BAR_HEIGHT,
            );
            bar_button::fill(cell, true, false, theme)
        };
        let handle = cx.entity();
        let (stop, stop_id) = (handle.clone(), id.clone());
        let (edit, edit_id) = (handle, id.clone());
        let edit_label = i18n.text(Message::DuplicateEdit);
        div()
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .child(separator::vertical(theme.border).mr_0())
            .when(searching, |bar| {
                bar.child(
                    bar_button::labelled(control("stop"), rems(0.375))
                        .child(i18n.text(Message::DuplicateStop))
                        .on_click(move |_, window, cx| {
                            stop.update(cx, |this, cx| {
                                this.stop_duplicate_search(&stop_id, cx);
                                window.focus(&this.focus_handle, cx);
                            });
                        }),
                )
            })
            .child(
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
                        edit.update(cx, |this, cx| this.edit_duplicates(&edit_id, window, cx));
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "tests/navigation_bar.rs"]
mod tests;
