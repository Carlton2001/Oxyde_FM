//! The settings' second page: every keyboard shortcut, rendered from the Markdown
//! pages of `docs/guides/shortcuts`, which GitHub shows as they are and where they
//! can be edited.
use super::{viewer::Viewer, OxydeApp};
use crate::i18n::Language;
use gpui::*;

/// The page in `language`.
pub(crate) fn source(language: Language) -> &'static str {
    match language {
        Language::French => include_str!("../../../../docs/guides/shortcuts/fr.md"),
        Language::English => include_str!("../../../../docs/guides/shortcuts/en.md"),
        Language::German => include_str!("../../../../docs/guides/shortcuts/de.md"),
        Language::Spanish => include_str!("../../../../docs/guides/shortcuts/es.md"),
        Language::Italian => include_str!("../../../../docs/guides/shortcuts/it.md"),
    }
}

impl OxydeApp {
    /// Shows the shortcuts in the settings' pane instead of the preferences, or the
    /// preferences again.
    pub(crate) fn show_settings_shortcuts(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown == self.regions.shortcuts.is_some() {
            return;
        }
        self.regions.shortcuts = shown.then(|| self.shortcuts_document(cx));
        self.close_settings_list();
        cx.notify();
    }

    fn shortcuts_document(&self, cx: &mut Context<Self>) -> (Language, Entity<Viewer>) {
        let owner = cx.entity();
        let language = self.language;
        (
            language,
            cx.new(|cx| Viewer::document(&owner, source(language), cx)),
        )
    }

    /// The page shown, and whether it speaks the interface's language.
    pub(crate) fn settings_shortcuts(&self) -> Option<(Entity<Viewer>, bool)> {
        self.regions
            .shortcuts
            .as_ref()
            .map(|(language, page)| (page.clone(), *language == self.language))
    }

    /// Writes the page shown again in the interface's language.
    pub(crate) fn translate_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self
            .regions
            .shortcuts
            .as_ref()
            .is_some_and(|(language, _)| *language != self.language)
        {
            self.regions.shortcuts = Some(self.shortcuts_document(cx));
            cx.notify();
        }
    }

    /// F1: the settings open on the shortcuts.
    pub(super) fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_open() {
            self.toggle_settings(window, cx);
        }
        self.show_settings_shortcuts(true, cx);
    }

    /// Up, Down, the pages, Home and End scroll the shortcuts while shown; true when
    /// they took the key.
    pub(super) fn shortcuts_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let scrolls = matches!(
            keystroke.key.as_str(),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end"
        );
        let Some((_, page)) = &self.regions.shortcuts else {
            return false;
        };
        scrolls
            && !keystroke.modifiers.modified()
            && page.update(cx, |page, cx| page.document_key(keystroke, cx))
    }
}

#[cfg(test)]
#[path = "shortcuts_page/tests/documents.rs"]
mod tests;
