//! The themes chosen: applied to every window, saved, and alternating with the system's
//! light and dark modes when they follow it.

use super::OxydeApp;
use crate::theme::{ColorVision, CustomTheme, OxydeTheme, ThemeChoice};
use gpui::*;

impl OxydeApp {
    /// The system's mode read at startup (`Platform::prefers_dark`). A change GPUI reported
    /// meanwhile is newer, and wins.
    pub fn learn_system_mode(&mut self, dark: Option<bool>, cx: &mut Context<Self>) {
        if self.theme_selection.system_dark().is_none() {
            self.system_mode_changed(dark, cx);
        }
    }

    /// GPUI tells each window a change of mode: every window that can be the only one left
    /// listens. Only a change counts: GPUI also calls when a window opens or changes its
    /// decorations, and on Linux it answers light until the desktop has told it.
    pub(crate) fn observe_system_mode(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let dark = |window: &Window| {
            matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            )
        };
        let mut last = dark(window);
        cx.observe_window_appearance(window, move |app, window, cx| {
            let dark = dark(window);
            if dark != std::mem::replace(&mut last, dark) {
                app.system_mode_changed(Some(dark), cx);
            }
        })
    }

    fn system_mode_changed(&mut self, dark: Option<bool>, cx: &mut Context<Self>) {
        if self.theme_selection.system_dark() == dark {
            return;
        }
        let in_view = self.theme_selection.in_view().clone();
        self.theme_selection.set_system_dark(dark);
        // A theme being edited stays in view: leaving its editor applies this one.
        if *self.theme_selection.in_view() != in_view && !self.theme_previewed {
            self.apply_theme(cx);
        }
        // The theme window names the mode.
        cx.refresh_windows();
    }

    pub(crate) fn choose_theme(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        let before = self.theme_selection.clone();
        self.theme_selection
            .choose(choice, &self.config.custom_themes);
        if self.theme_selection == before {
            return;
        }
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    pub(crate) fn set_theme_follows_system(&mut self, follows: bool, cx: &mut Context<Self>) {
        self.theme_selection.set_follows_system(follows);
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    /// The theme window closed: the theme of the system's mode shows again.
    pub(crate) fn end_theme_preview(&mut self, cx: &mut Context<Self>) {
        if self.theme_previewed || self.theme_selection.previews_other_mode() {
            self.theme_selection.end_preview();
            self.apply_theme(cx);
        }
    }

    /// Show the selection again, after a draft's preview.
    pub(crate) fn apply_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_previewed = false;
        cx.set_global(OxydeTheme::for_choice(
            self.theme_selection.in_view(),
            &self.config.custom_themes,
            self.color_vision(),
        ));
        cx.refresh_windows();
    }

    /// Draw every window with an unsaved theme, as the theme editor changes it.
    pub(crate) fn preview_theme(&mut self, theme: OxydeTheme, cx: &mut Context<Self>) {
        self.theme_previewed = true;
        cx.set_global(theme);
        cx.refresh_windows();
    }

    pub(crate) fn color_vision(&self) -> ColorVision {
        ColorVision::from_id(&self.config.color_vision)
    }

    /// Recolors every theme.
    pub(crate) fn set_color_vision(&mut self, vision: ColorVision, cx: &mut Context<Self>) {
        if self.color_vision() == vision {
            return;
        }
        self.config.color_vision = vision.as_str().into();
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    pub(crate) fn custom_themes(&self) -> &[CustomTheme] {
        &self.config.custom_themes
    }

    /// Add or replace a user theme and select it.
    pub(crate) fn save_custom_theme(&mut self, theme: CustomTheme, cx: &mut Context<Self>) {
        let (id, base) = (theme.id.clone(), theme.base());
        match self
            .config
            .custom_themes
            .iter_mut()
            .find(|saved| saved.id == id)
        {
            Some(saved) => *saved = theme,
            None => self.config.custom_themes.push(theme),
        }
        let custom = &self.config.custom_themes;
        self.theme_selection.refit(custom, base);
        self.theme_selection.choose(ThemeChoice::Custom(id), custom);
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    /// A deleted theme in use gives way to the built-in theme it started from.
    pub(crate) fn delete_custom_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self
            .config
            .custom_themes
            .iter()
            .position(|theme| theme.id == id)
        else {
            return;
        };
        let removed = self.config.custom_themes.remove(index);
        self.theme_selection
            .refit(&self.config.custom_themes, removed.base());
        self.apply_theme(cx);
        self.save_preferences(cx);
    }
}

#[cfg(test)]
#[path = "themes/tests/system_mode.rs"]
mod tests;
