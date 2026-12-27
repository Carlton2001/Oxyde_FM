//! What makes two files duplicates, and the folders left out: checkboxes kept from one
//! search to the next.
use super::DuplicateWindow;
use crate::i18n::{I18nContext, Message};
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_search::commands::duplicates::DuplicateSearchOptions;
use serde::Deserialize;

pub(super) const COUNT: usize = 5;
/// The first ones tell what is compared; the others what is left out.
const COMPARED: usize = 3;

/// In the order shown: name, size, content, then the folders and the hard links left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Criteria([bool; COUNT]);

impl Default for Criteria {
    fn default() -> Self {
        Self([true, true, false, true, true])
    }
}

impl From<DuplicateSearchOptions> for Criteria {
    fn from(options: DuplicateSearchOptions) -> Self {
        Self([
            options.by_name,
            options.by_size,
            options.by_content,
            options.skip_managed_folders,
            options.skip_hard_links,
        ])
    }
}

impl Criteria {
    /// As the preferences keep them. Those saved before something could be left out hold
    /// fewer values.
    pub(super) fn saved(value: Option<&serde_json::Value>) -> Self {
        let Some(saved) = value.and_then(|value| <Vec<bool>>::deserialize(value).ok()) else {
            return Self::default();
        };
        let mut criteria = Self::default();
        if saved.len() < COMPARED {
            return criteria;
        }
        for (value, saved) in criteria.0.iter_mut().zip(saved) {
            *value = saved;
        }
        criteria
    }

    fn to_save(self) -> serde_json::Value {
        serde_json::json!(self.0)
    }

    pub(super) fn options(self) -> DuplicateSearchOptions {
        let [by_name, by_size, by_content, skip_managed_folders, skip_hard_links] = self.0;
        DuplicateSearchOptions {
            by_name,
            by_size,
            by_content,
            skip_managed_folders,
            skip_hard_links,
        }
    }

    /// Whether something is compared.
    pub(super) fn compares(self) -> bool {
        self.0[..COMPARED].contains(&true)
    }
}

impl DuplicateWindow {
    pub(super) fn render_criteria(
        &self,
        theme: OxydeTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = || {
            div()
                .flex_none()
                .rounded(super::sources::PANEL_RADIUS)
                .border(rems(0.0625))
                .border_color(theme.border)
                .bg(theme.header)
                .p(rems(0.75))
                .flex()
                .flex_col()
                .gap(rems(0.6))
        };
        let compared = [
            Message::DuplicateName,
            Message::DuplicateSize,
            Message::DuplicateContent,
        ];
        let mut comparisons = panel();
        for (index, message) in compared.into_iter().enumerate() {
            comparisons = comparisons.child(self.criterion(index, message, theme, window, cx));
        }
        div()
            .flex()
            .flex_col()
            .child(
                crate::components::tool_window::section(
                    cx.i18n().text(Message::DuplicateSettings),
                    Some("icons/settings-2.svg"),
                    cx,
                )
                .mb(rems(0.5)),
            )
            .child(comparisons)
            .child(
                panel()
                    .mt(rems(0.75))
                    .child(self.criterion(
                        COMPARED,
                        Message::DuplicateSkipManaged,
                        theme,
                        window,
                        cx,
                    ))
                    .child(self.criterion(
                        COMPARED + 1,
                        Message::DuplicateSkipHardLinks,
                        theme,
                        window,
                        cx,
                    )),
            )
    }

    fn criterion(
        &self,
        index: usize,
        message: Message,
        theme: OxydeTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = &self.option_focus[index];
        div()
            .id(("criterion", index))
            .track_focus(focus)
            .tab_index(0)
            .flex()
            .items_start()
            .gap(rems(0.5))
            .child(crate::elements::focus_ring::focus_ring(
                crate::elements::checkbox::checkbox(theme, self.criteria.0[index], false),
                crate::elements::focus_ring::keyboard_focused(focus, window),
                false,
                theme,
            ))
            .child(div().flex_1().min_w_0().child(cx.i18n().text(message)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.criteria.0[index] = !this.criteria.0[index];
                let saved = this.criteria.to_save();
                let _ = this.owner.update(cx, |owner, cx| {
                    owner.config.duplicate_search_options = Some(saved);
                    owner.save_preferences(cx);
                });
                cx.notify();
            }))
    }
}

#[cfg(test)]
#[path = "tests/criteria.rs"]
mod tests;
