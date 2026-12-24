//! The strip above the duplicates: where they were searched, how many there are, and the
//! search's progress.
use super::{parse_duplicates_path, OxydeApp, Stage, TabState};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::date_groups::{group_for_file, GroupMode};
use crate::elements::button::Button;
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_search::commands::duplicates::{DuplicateStage, DuplicatesProgress};

fn counts(groups: usize, files: usize, i18n: &I18n) -> String {
    let mut args = FluentArgs::new();
    args.set("groups", groups);
    args.set("group_count", format_number(groups as u64, i18n.language()));
    args.set("file_count", files);
    args.set("file_number", format_number(files as u64, i18n.language()));
    format!(
        "{}, {}",
        i18n.text_with_args(Message::DuplicateGroups, &args),
        i18n.text_with_args(Message::DuplicateFiles, &args)
    )
}

fn progress_text(progress: &DuplicatesProgress, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set(
        "current",
        format_number(progress.current as u64, i18n.language()),
    );
    args.set(
        "total",
        format_number(progress.total as u64, i18n.language()),
    );
    i18n.text_with_args(
        if progress.stage == DuplicateStage::Scanning {
            Message::DuplicateScanning
        } else {
            Message::DuplicateHashing
        },
        &args,
    )
}

/// A searched location as the banner names it: its folder, or a volume's root as it is.
fn location_name(root: &str) -> String {
    root.trim_end_matches(std::path::is_separator)
        .rsplit(std::path::is_separator)
        .next()
        .filter(|name| !name.is_empty())
        .map(oxyde_core::utils::path_text::display)
        .unwrap_or_else(|| root.to_owned())
}

impl TabState {
    /// Folds every group, or unfolds them all once none is left open.
    fn toggle_all_duplicates(&mut self) {
        if self.has_open_duplicates() {
            let today = chrono::Local::now().date_naive();
            let groups: Vec<_> = self
                .files
                .iter()
                .map(|file| group_for_file(file, GroupMode::Duplicates, today))
                .collect();
            self.collapsed_groups.extend(groups);
        } else {
            self.collapsed_groups.clear();
        }
        self.list_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.0), px(0.0)));
    }

    fn has_open_duplicates(&self) -> bool {
        let today = chrono::Local::now().date_naive();
        self.collapsed_groups.is_empty()
            || self.filtered_files().iter().any(|file| {
                !self
                    .collapsed_groups
                    .contains(&group_for_file(file, GroupMode::Duplicates, today))
            })
    }
}

impl OxydeApp {
    pub(crate) fn render_duplicates_banner(
        &self,
        pane_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let id = tab.id.clone();
        let roots = parse_duplicates_path(&tab.path)
            .map(|(roots, _)| roots)
            .unwrap_or_default();
        let names: Vec<String> = roots.iter().map(|root| location_name(root)).collect();
        let places: Vec<String> = roots
            .iter()
            .map(|root| oxyde_core::utils::path_text::display(root))
            .collect();
        let results = tab.shown_duplicates();
        let progress = match results.map(|results| &results.stage) {
            Some(Stage::Searching(search)) => search.1.lock().ok().map(|progress| progress.clone()),
            _ => None,
        };
        let (listed, unreadable) = match results {
            Some(results) => match &results.stage {
                Stage::Found { unreadable, .. } => {
                    (Some((results.groups, results.files)), *unreadable)
                }
                _ => (None, 0),
            },
            None => (None, 0),
        };
        let has_groups = listed.is_some_and(|(groups, _)| groups > 0);
        let open = has_groups && tab.has_open_duplicates();
        let handle = cx.entity();
        let (stop, stop_id) = (handle.clone(), id.clone());
        let (fold, fold_id) = (handle.clone(), id.clone());
        let (edit, edit_id) = (handle.clone(), id.clone());
        let (clear, clear_id) = (handle, id.clone());
        div()
            .flex()
            .items_center()
            .gap(rems(0.75))
            .px(rems(1.0))
            .h(rems(2.0))
            .flex_none()
            .bg(theme.search_banner)
            .border_b(rems(0.0625))
            .border_color(theme.border)
            .text_size(rems(0.8125))
            .child(
                svg()
                    .path("icons/files.svg")
                    .size(rems(1.0))
                    .flex_none()
                    .text_color(theme.accent),
            )
            .child(
                div()
                    .flex_none()
                    .rounded_sm()
                    .border(rems(0.0625))
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .px(rems(0.375))
                    .py(rems(0.125))
                    .text_size(rems(0.625))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child(cx.i18n().text(Message::DuplicateTabTitle).to_uppercase()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("duplicate-roots-{id}")))
                    .min_w_0()
                    .truncate()
                    .text_color(theme.accent)
                    .fixed_tooltip(Tooltip::text(places.join("\n")))
                    .child(names.join(", ")),
            )
            .when_some(listed.filter(|_| has_groups), |bar, (groups, files)| {
                bar.child(
                    div()
                        .flex_none()
                        .text_color(theme.text_muted)
                        .tabular_figures()
                        .child(counts(groups, files, cx.i18n())),
                )
            })
            .child(div().flex_1())
            .when(unreadable > 0, |bar| {
                let mut args = FluentArgs::new();
                args.set("count", unreadable);
                args.set(
                    "number",
                    format_number(unreadable as u64, cx.i18n().language()),
                );
                let text = cx
                    .i18n()
                    .text_with_args(Message::DuplicateUnreadable, &args);
                bar.child(
                    div()
                        .id(SharedString::from(format!("duplicate-unreadable-{id}")))
                        .min_w_0()
                        .truncate()
                        .text_color(theme.warning_text)
                        .fixed_tooltip(Tooltip::text(text.clone()))
                        .child(text),
                )
            })
            .when_some(progress, |bar, progress| {
                bar.child(
                    div()
                        .flex_none()
                        .text_color(theme.text_muted)
                        .tabular_figures()
                        .child(progress_text(&progress, cx.i18n())),
                )
                .child(
                    div().flex_none().child(
                        Button::new(SharedString::from(format!("duplicate-stop-{id}")))
                            .label(cx.i18n().text(Message::DuplicateStop))
                            .label_size(13.0)
                            .on_click(move |window, cx| {
                                stop.update(cx, |this, cx| {
                                    this.stop_duplicate_search(&stop_id, cx);
                                    window.focus(&this.focus_handle, cx);
                                });
                            }),
                    ),
                )
            })
            .when(has_groups, |bar| {
                bar.child(
                    div()
                        .id(SharedString::from(format!("duplicate-fold-{id}")))
                        .flex_none()
                        .size(rems(1.5))
                        .rounded(rems(0.25))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |style| style.bg(theme.control_hover))
                        .fixed_tooltip(Tooltip::text(cx.i18n().text(if open {
                            Message::SidebarCollapseAll
                        } else {
                            Message::ExpandAll
                        })))
                        .on_click(move |_, _, cx| {
                            fold.update(cx, |this, cx| {
                                if let Some(tab) = this.tab_mut(&fold_id) {
                                    tab.toggle_all_duplicates();
                                }
                                cx.notify();
                            });
                        })
                        .child(
                            svg()
                                .path(if open {
                                    "icons/chevrons-up.svg"
                                } else {
                                    "icons/chevrons-down.svg"
                                })
                                .size(rems(0.875))
                                .text_color(theme.text),
                        ),
                )
            })
            .child(
                div().flex_none().child(
                    Button::new(SharedString::from(format!("duplicate-edit-{id}")))
                        .icon("icons/sliders-horizontal.svg")
                        .label(cx.i18n().text(Message::DuplicateEdit))
                        .label_size(13.0)
                        .on_click(move |window, cx| {
                            edit.update(cx, |this, cx| this.edit_duplicates(&edit_id, window, cx));
                        }),
                ),
            )
            .child(
                div().flex_none().child(
                    Button::new(SharedString::from(format!("duplicate-clear-{id}")))
                        .icon("icons/x.svg")
                        .label(cx.i18n().text(Message::QuickSearchClear))
                        .label_size(13.0)
                        .on_click(move |window, cx| {
                            clear.update(cx, |this, cx| {
                                this.close_duplicates(&clear_id, cx);
                                window.focus(&this.focus_handle, cx);
                            });
                        }),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "tests/banner.rs"]
mod tests;
