//! The options of the whole batch, under the rules: only those that matter show.
use super::controls::labelled;
use super::{labels, BatchRenameWindow};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_lib::commands::batch_rename::{numbers, Order, Scope};

impl BatchRenameWindow {
    pub(super) fn render_options(&self, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let text = |message| cx.i18n().text(message);
        let (scope_label, scope) = (
            text(Message::BatchAppliesTo),
            text(labels::scope(self.recipe.scope)),
        );
        let (order_label, order) = (
            text(Message::BatchNumberingOrder),
            text(labels::order(self.recipe.numbering.order)),
        );
        let (descending_label, folders, linked, duplicates, windows) = (
            text(Message::BatchDescending),
            text(Message::BatchPerFolder),
            text(Message::BatchLinkFiles),
            text(Message::BatchNumberDuplicates),
            text(Message::BatchWindowsNames),
        );
        let title = crate::ui::components::tool_window::section(
            text(Message::BatchOptions),
            Some("icons/settings-2.svg"),
            cx,
        );
        let scope = self.select("batch-scope", scope, cx);
        let mut options = div()
            .mt(rems(1.25))
            .flex()
            .flex_col()
            .gap(rems(0.625))
            .child(title)
            .child(labelled(scope_label, scope, theme));
        let numbered = numbers(&self.recipe);
        if numbered {
            let order = self.select("batch-order", order, cx);
            options = options.child(labelled(order_label, order, theme));
        }
        // The list's own order is reversed by moving its rows.
        let descending = self.recipe.numbering.descending;
        if numbered && (descending || self.recipe.numbering.order != Order::List) {
            options = options.child(self.check(
                "batch-descending",
                descending_label,
                descending,
                cx,
                |this, _, cx| {
                    let numbering = &mut this.recipe.numbering;
                    numbering.descending = !numbering.descending;
                    this.refresh(cx);
                },
            ));
        }
        // Folders matter once the list has several.
        if numbered && (self.recipe.numbering.per_folder || self.several_folders()) {
            let checked = self.recipe.numbering.per_folder;
            options = options.child(self.check(
                "batch-per-folder",
                folders,
                checked,
                cx,
                |this, _, cx| {
                    let numbering = &mut this.recipe.numbering;
                    numbering.per_folder = !numbering.per_folder;
                    this.refresh(cx);
                },
            ));
        }
        // On by default, it matters only once the list holds files of one shot.
        let stems = matches!(self.recipe.scope, Scope::Stem | Scope::LastStem);
        if stems && self.evaluation.groups > 0 {
            let checked = self.recipe.link_files;
            options =
                options.child(
                    self.check("batch-link", linked, checked, cx, |this, _, cx| {
                        this.recipe.link_files = !this.recipe.link_files;
                        this.refresh(cx);
                    }),
                );
        }
        options = options.child(self.check(
            "batch-number-duplicates",
            duplicates,
            self.number_duplicates,
            cx,
            |this, _, cx| {
                this.number_duplicates = !this.number_duplicates;
                this.refresh(cx);
            },
        ));
        // Windows refuses these names already.
        if !cfg!(target_os = "windows") {
            let checked = self.recipe.windows_names;
            options =
                options.child(
                    self.check("batch-windows", windows, checked, cx, |this, _, cx| {
                        this.recipe.windows_names = !this.recipe.windows_names;
                        this.refresh(cx);
                    }),
                );
        }
        options
    }

    /// The list holds entries of several folders.
    pub(super) fn several_folders(&self) -> bool {
        let mut folders = self.paths.iter().map(|path| path.parent());
        let first = folders.next();
        first.is_some_and(|first| folders.any(|folder| folder != first))
    }
}
