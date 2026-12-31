//! Which theme shows: one kept whatever the system does, or one for its light mode and one
//! for its dark mode.

use super::{is_light_background, CustomTheme, ThemeChoice, ThemeId, ThemeSeed};
use gpui::rgb;
use oxyde_config::models::config::AppConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSelection {
    /// Asked for: it waits while the system's mode is unknown.
    follows_system: bool,
    light: ThemeChoice,
    dark: ThemeChoice,
    shown: ThemeChoice,
    /// The system's mode, `None` until known or where the desktop does not tell it.
    system_dark: Option<bool>,
    /// The other mode's theme is in view, to see it before the system changes. Never saved.
    previews_other_mode: bool,
}

/// The default theme of each mode.
fn default_for(light: bool) -> ThemeChoice {
    ThemeChoice::Builtin(if light { ThemeId::Light } else { ThemeId::Dark })
}

/// The six seeds of `choice`.
pub(crate) fn colors(choice: &ThemeChoice, custom: &[CustomTheme]) -> [u32; 6] {
    match choice {
        ThemeChoice::Builtin(id) => ThemeSeed::for_id(*id).colors(),
        ThemeChoice::Custom(id) => custom
            .iter()
            .find(|theme| &theme.id == id)
            .map(|theme| theme.colors(ThemeSeed::for_id(theme.base()).colors()))
            .unwrap_or_else(|| ThemeSeed::for_id(ThemeId::default()).colors()),
    }
}

/// Whether a theme of these seeds is a light one. The active pane tells, always in view,
/// where the first seed only shows in a split view.
pub(crate) fn are_light(colors: [u32; 6]) -> bool {
    is_light_background(rgb(ThemeSeed::from_colors(colors).active_background).into())
}

/// Whether `choice` is a light theme: a user theme's own colors tell, not its base.
pub(crate) fn is_light(choice: &ThemeChoice, custom: &[CustomTheme]) -> bool {
    match choice {
        ThemeChoice::Builtin(id) => id.is_light(),
        ThemeChoice::Custom(_) => are_light(colors(choice, custom)),
    }
}

impl ThemeSelection {
    /// A mode without a theme of its own takes the one shown when it fits, else Oxyde's.
    pub fn from_config(config: &AppConfig, system_dark: Option<bool>) -> Self {
        let custom = &config.custom_themes;
        let shown = ThemeChoice::from_config(&config.theme, custom);
        let of_mode = |value: &str, light: bool| {
            let choice = if value.is_empty() {
                shown.clone()
            } else {
                ThemeChoice::from_config(value, custom)
            };
            if is_light(&choice, custom) == light {
                choice
            } else {
                default_for(light)
            }
        };
        let mut selection = Self {
            follows_system: config.theme_follows_system,
            light: of_mode(&config.light_theme, true),
            dark: of_mode(&config.dark_theme, false),
            shown,
            system_dark,
            previews_other_mode: false,
        };
        selection.follow();
        selection
    }

    pub fn write_to(&self, config: &mut AppConfig) {
        config.theme = self.shown.to_config();
        config.theme_follows_system = self.follows_system;
        config.light_theme = self.light.to_config();
        config.dark_theme = self.dark.to_config();
    }

    pub fn shown(&self) -> &ThemeChoice {
        &self.shown
    }

    /// The theme shown, or the other mode's during its preview.
    pub(crate) fn in_view(&self) -> &ThemeChoice {
        match self.system_dark {
            Some(true) if self.previews_other_mode() => &self.light,
            Some(false) if self.previews_other_mode() => &self.dark,
            _ => &self.shown,
        }
    }

    pub(crate) fn previews_other_mode(&self) -> bool {
        self.previews_other_mode && self.follows_system()
    }

    pub(crate) fn end_preview(&mut self) {
        self.previews_other_mode = false;
    }

    /// Whether the system tells its mode, without which there is nothing to follow.
    pub(crate) fn can_follow_system(&self) -> bool {
        self.system_dark.is_some()
    }

    pub(crate) fn follows_system(&self) -> bool {
        self.follows_system && self.can_follow_system()
    }

    pub(crate) fn system_dark(&self) -> Option<bool> {
        self.system_dark
    }

    /// Whether `choice` is the theme in use, or the one either mode uses.
    pub(crate) fn selects(&self, choice: &ThemeChoice) -> bool {
        if self.follows_system() {
            *choice == self.light || *choice == self.dark
        } else {
            *choice == self.shown
        }
    }

    /// Takes `choice` for its mode, and puts it in view: as a preview when the system is in
    /// the other mode.
    pub(crate) fn choose(&mut self, choice: ThemeChoice, custom: &[CustomTheme]) {
        let light = is_light(&choice, custom);
        self.previews_other_mode = self.follows_system() && self.system_dark == Some(light);
        let of_mode = if light {
            &mut self.light
        } else {
            &mut self.dark
        };
        *of_mode = choice.clone();
        self.shown = choice;
        self.follow();
    }

    /// Turned off, the theme in view stays.
    pub(crate) fn set_follows_system(&mut self, follows: bool) {
        self.shown = self.in_view().clone();
        self.end_preview();
        self.follows_system = follows;
        self.follow();
    }

    pub(crate) fn set_system_dark(&mut self, dark: Option<bool>) {
        // The mode previewed is now the system's.
        self.end_preview();
        self.system_dark = dark;
        self.follow();
    }

    /// Once the user themes changed: one deleted gives way to `replacement`, and one whose
    /// new colors left its mode to Oxyde's theme for it.
    pub(crate) fn refit(&mut self, custom: &[CustomTheme], replacement: ThemeId) {
        let missing = |choice: &ThemeChoice| match choice {
            ThemeChoice::Builtin(_) => false,
            ThemeChoice::Custom(id) => !custom.iter().any(|theme| &theme.id == id),
        };
        for (choice, light) in [(&mut self.light, true), (&mut self.dark, false)] {
            if missing(choice) {
                *choice = ThemeChoice::Builtin(replacement);
            }
            if is_light(choice, custom) != light {
                *choice = default_for(light);
            }
        }
        if missing(&self.shown) {
            self.shown = ThemeChoice::Builtin(replacement);
        }
        self.follow();
    }

    fn follow(&mut self) {
        if let (true, Some(dark)) = (self.follows_system, self.system_dark) {
            self.shown = if dark { &self.dark } else { &self.light }.clone();
        }
    }
}

#[cfg(test)]
#[path = "tests/selection.rs"]
mod tests;
