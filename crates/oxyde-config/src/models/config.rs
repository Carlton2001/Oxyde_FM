use oxyde_core::models::error::CommandError;
use oxyde_rename::commands::batch_rename::{Draft, SavedRecipe};
use serde::{Deserialize, Serialize};
use std::fs;
mod viewer_applications;
pub use viewer_applications::viewer_application_name;
#[cfg(test)]
#[path = "config/tests/viewer.rs"]
mod viewer_tests;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_placement: Option<WindowPlacement>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tool_window_placements: std::collections::BTreeMap<String, WindowPlacement>,
    /// The theme shown last, which older versions read as the only one.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// `light_theme` and `dark_theme` alternate with the system's mode. On for a new
    /// configuration; one that predates it keeps its theme.
    #[serde(default)]
    pub theme_follows_system: bool,
    /// The theme of each mode; empty until chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub light_theme: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dark_theme: String,
    /// Themes the user created, saved in `themes.json` so that resetting or
    /// deleting `config.json` keeps them. Older versions stored them here.
    #[serde(default, skip_serializing)]
    pub custom_themes: Vec<crate::models::custom_theme::CustomTheme>,
    /// Names the user gave volumes in Oxyde, by filesystem UUID. Saved in `volumes.json`,
    /// beside the themes and for the same reason; the disks themselves are not touched.
    #[serde(default, skip_serializing)]
    pub volume_names: std::collections::BTreeMap<String, String>,
    /// The batch rename recipes the user saved, in `rename-recipes.json` beside the themes
    /// and for the same reason.
    #[serde(default, skip_serializing)]
    pub rename_recipes: Vec<SavedRecipe>,
    /// What the batch rename window had when last closed, in `rename-recipes.json` too.
    #[serde(default, skip_serializing)]
    pub rename_draft: Option<Draft>,
    /// Width of the batch rename rules, in rems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_rename_rules_width: Option<f32>,
    /// `ColorVision` identifier; kept by a preferences reset.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color_vision: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default)]
    pub show_system: bool,
    #[serde(default)]
    pub use_system_icons: bool,
    #[serde(default)]
    pub date_format: String,
    #[serde(default = "default_true")]
    pub show_previews: bool,
    #[serde(default = "default_true")]
    pub viewer_markdown_rendered: bool,
    #[serde(default = "default_true")]
    pub viewer_syntax_highlighting: bool,
    #[serde(default = "default_true")]
    pub viewer_media_autoplay: bool,
    /// Percent, 0 to 100, for every sound Oxyde plays (the Viewer's audio and video).
    #[serde(default = "default_media_volume")]
    pub media_volume: u8,
    /// The application Space opens the selected item in, its path as written by
    /// `path_text::encode`; Oxyde's own Viewer window when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer_application: Option<String>,
    /// The applications added for Space, in the order added, to switch between them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewer_applications: Vec<String>,
    #[serde(default)]
    pub zip_quality: String,
    #[serde(default = "default_archive_format")]
    pub default_archive_format: String,
    #[serde(default)]
    pub seven_zip_quality: String,
    #[serde(default)]
    pub zstd_quality: String,
    #[serde(default)]
    pub gzip_quality: String,
    #[serde(default)]
    pub xz_quality: String,
    #[serde(default)]
    pub bzip2_quality: String,
    /// GPUI reference in logical pixels per rem.
    #[serde(default = "default_ui_rem_size")]
    pub ui_rem_size: u32,
    #[serde(default)]
    pub default_turbo_mode: bool,
    #[serde(default)]
    pub show_grid_thumbnails: bool,
    /// Card size of the grid view, `small` or `large`; empty for the default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub grid_size: String,
    #[serde(default)]
    pub show_checkboxes: bool,
    /// The actions bar below the navigation bar, with every action of the context menus.
    #[serde(default)]
    pub show_action_bar: bool,
    /// The actions bar's size: 0 small, 1 medium, 2 large.
    #[serde(default)]
    pub action_bar_size: u8,
    /// Octal Permissions column of the details view, offered on Unix only.
    #[serde(default)]
    pub show_permissions_column: bool,
    #[serde(default)]
    pub sync_sidebar_with_path: bool,
    #[serde(default)]
    pub show_network: bool,
    #[serde(default = "default_true", alias = "show_onedrive")]
    pub show_cloud_roots: bool,
    /// Pinned folder paths in the order chosen inside Oxyde. The system file
    /// manager keeps its own order; folders missing here follow at the end.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_order: Vec<String>,
    /// Oxyde's own favorite folders, in their order: no system file manager shares them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<String>,
    /// Entries of the Windows menu shown in Oxyde's own, by canonical verb, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_shell_entries: Vec<String>,
    /// The sidebar's Favorites entry is folded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorites_collapsed: bool,
    /// The sidebar's Pinned entry is folded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned_collapsed: bool,
    /// Width of the operations window's list, in rems, as last dragged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operations_list_width: Option<f32>,
    #[serde(default = "default_true")]
    pub confirm_delete: bool,
    /// The single window's workspace before several main windows: read once, to
    /// migrate it into `session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_state: Option<serde_json::Value>,
    /// The main windows and their workspaces, interpreted and validated by the GPUI views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<serde_json::Value>,
    /// The application that opened folders before Oxyde was made their default, given
    /// back when that choice is turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_handler_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_search_options: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_search_window_size: Option<serde_json::Value>,
    /// View, sort and last folder of the file chooser other applications open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_chooser_options: Option<serde_json::Value>,
}

fn default_archive_format() -> String {
    "zip".into()
}

fn default_theme() -> String {
    "dark".to_string()
}
fn default_language() -> String {
    "fr".to_string()
}

fn default_true() -> bool {
    true
}

fn default_media_volume() -> u8 {
    100
}

fn default_ui_rem_size() -> u32 {
    16
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window_placement: None,
            tool_window_placements: Default::default(),
            theme: default_theme(),
            theme_follows_system: true,
            light_theme: String::new(),
            dark_theme: String::new(),
            custom_themes: Vec::new(),
            rename_recipes: Vec::new(),
            rename_draft: None,
            batch_rename_rules_width: None,
            volume_names: Default::default(),
            color_vision: String::new(),
            language: default_language(),
            show_hidden: false,
            show_system: false,
            use_system_icons: false,
            date_format: String::new(),
            show_previews: true,
            viewer_markdown_rendered: true,
            viewer_syntax_highlighting: true,
            viewer_media_autoplay: true,
            media_volume: default_media_volume(),
            viewer_application: None,
            viewer_applications: Vec::new(),
            default_archive_format: default_archive_format(),
            zip_quality: "fast".to_string(),
            seven_zip_quality: "fast".to_string(),
            zstd_quality: "fast".to_string(),
            gzip_quality: "fast".to_string(),
            xz_quality: "fast".to_string(),
            bzip2_quality: "fast".to_string(),
            ui_rem_size: default_ui_rem_size(),
            default_turbo_mode: true,
            show_grid_thumbnails: false,
            grid_size: String::new(),
            show_checkboxes: false,
            show_action_bar: false,
            action_bar_size: 0,
            show_permissions_column: false,
            sync_sidebar_with_path: false,
            show_network: true,
            show_cloud_roots: true,
            pinned_order: Vec::new(),
            favorites: Vec::new(),
            pinned_shell_entries: Vec::new(),
            favorites_collapsed: false,
            pinned_collapsed: false,
            operations_list_width: None,
            confirm_delete: true,
            workspace_state: None,
            session: None,
            folder_handler_before: None,
            duplicate_search_options: None,
            duplicate_search_window_size: None,
            file_chooser_options: None,
        }
    }
}

impl AppConfig {
    pub fn for_system_locale(locale: Option<&str>) -> Self {
        Self {
            language: super::preferences::Language::from_system_locale(locale)
                .as_str()
                .into(),
            ..Self::default()
        }
    }

    /// Restore preferences while retaining workspace and duplicate-search state.
    pub fn reset_preferences(&mut self) {
        let workspace_state = self.workspace_state.take();
        let session = self.session.take();
        let duplicate_search_options = self.duplicate_search_options.take();
        let duplicate_search_window_size = self.duplicate_search_window_size.take();
        let file_chooser_options = self.file_chooser_options.take();
        let operations_list_width = self.operations_list_width;
        let window_placement = self.window_placement;
        let tool_window_placements = std::mem::take(&mut self.tool_window_placements);
        let custom_themes = std::mem::take(&mut self.custom_themes);
        let volume_names = std::mem::take(&mut self.volume_names);
        let rename_recipes = std::mem::take(&mut self.rename_recipes);
        let rename_draft = self.rename_draft.take();
        let batch_rename_rules_width = self.batch_rename_rules_width;
        let color_vision = std::mem::take(&mut self.color_vision);
        let pinned_order = std::mem::take(&mut self.pinned_order);
        let favorites = std::mem::take(&mut self.favorites);
        let pinned_shell_entries = std::mem::take(&mut self.pinned_shell_entries);
        let favorites_collapsed = self.favorites_collapsed;
        let pinned_collapsed = self.pinned_collapsed;
        // The applications added for Space stay offered; the Viewer takes Space back.
        let viewer_applications = std::mem::take(&mut self.viewer_applications);
        // The system's setting outlives a reset: keep what turning it off gives back.
        let folder_handler_before = self.folder_handler_before.take();
        *self = Self {
            pinned_order,
            favorites,
            pinned_shell_entries,
            favorites_collapsed,
            pinned_collapsed,
            viewer_applications,
            folder_handler_before,
            custom_themes,
            volume_names,
            rename_recipes,
            rename_draft,
            batch_rename_rules_width,
            color_vision,
            workspace_state,
            session,
            duplicate_search_options,
            duplicate_search_window_size,
            file_chooser_options,
            operations_list_width,
            window_placement,
            tool_window_placements,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod reset_tests {
    use super::AppConfig;

    #[test]
    fn reset_restores_defaults_and_preserves_workspace_and_search_state() {
        let mut config = AppConfig {
            theme: "light".into(),
            theme_follows_system: false,
            light_theme: "github-light".into(),
            language: "en".into(),
            ui_rem_size: 24,
            show_hidden: true,
            zip_quality: "best".into(),
            default_turbo_mode: false,
            workspace_state: Some(serde_json::json!({"tabs": ["C:/"]})),
            session: Some(serde_json::json!({"windows": []})),
            duplicate_search_options: Some(serde_json::json!([true, false, true])),
            duplicate_search_window_size: Some(serde_json::json!([900.0, 650.0])),
            operations_list_width: Some(20.0),
            pinned_shell_entries: vec!["rotate90".into()],
            window_placement: Some(super::WindowPlacement {
                x: -800.0,
                y: 30.0,
                width: 700.0,
                height: 500.0,
                maximized: true,
            }),
            ..AppConfig::default()
        };
        let previous = config.clone();
        config.reset_preferences();
        assert_eq!(config.theme, "dark");
        assert!(config.theme_follows_system);
        assert_eq!(config.light_theme, "");
        assert_eq!(config.language, "fr");
        assert_eq!(config.ui_rem_size, 16);
        assert!(!config.show_hidden);
        assert_eq!(config.zip_quality, "fast");
        assert!(config.default_turbo_mode);
        assert_eq!(config.workspace_state, previous.workspace_state);
        assert_eq!(config.session, previous.session);
        assert_eq!(
            config.duplicate_search_options,
            previous.duplicate_search_options
        );
        assert_eq!(
            config.duplicate_search_window_size,
            previous.duplicate_search_window_size
        );
        assert_eq!(config.operations_list_width, Some(20.0));
        assert_eq!(config.window_placement, previous.window_placement);
        assert_eq!(config.pinned_shell_entries, previous.pinned_shell_entries);
    }
}

/// Reads and atomically writes the configuration used by the GPUI workspace.
pub struct ConfigManager;

impl ConfigManager {
    pub fn config_path() -> Result<std::path::PathBuf, CommandError> {
        oxyde_platform_api::app_paths::config_dir()
            .map(|dir| dir.join("config.json"))
            .ok_or_else(|| CommandError::SystemError("Failed to get config directory".into()))
    }

    /// User themes live next to the configuration, outside of it.
    pub fn themes_path(config_path: &std::path::Path) -> std::path::PathBuf {
        config_path.with_file_name("themes.json")
    }

    /// The names given to volumes, also kept outside the configuration.
    pub fn volumes_path(config_path: &std::path::Path) -> std::path::PathBuf {
        config_path.with_file_name("volumes.json")
    }

    /// The saved batch rename recipes, also kept outside the configuration.
    pub fn recipes_path(config_path: &std::path::Path) -> std::path::PathBuf {
        config_path.with_file_name("rename-recipes.json")
    }

    pub fn read_from_path(path: &std::path::Path) -> Result<AppConfig, CommandError> {
        let mut config: AppConfig = match fs::read_to_string(path) {
            // Editors may save a byte order mark, which JSON does not allow.
            Ok(content) => {
                parse_config(content.strip_prefix('\u{feff}').unwrap_or(&content), path)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                AppConfig::for_system_locale(
                    oxyde_platform_api::platform::platform()
                        .interface_locale()
                        .as_deref(),
                )
            }
            Err(error) => return Err(CommandError::IoError(error.to_string())),
        };
        // Without `themes.json`, themes stored by older versions in `config.json` are kept
        // and move to `themes.json` at the next write.
        if let Some(file) = read_side_file::<ThemesFile>(&Self::themes_path(path))? {
            config.custom_themes = file.themes;
        }
        if let Some(file) = read_side_file::<VolumesFile>(&Self::volumes_path(path))? {
            config.volume_names = file.names;
        }
        if let Some(file) = read_side_file::<RecipesFile>(&Self::recipes_path(path))? {
            config.rename_recipes = file.recipes;
            config.rename_draft = file.draft.and_then(Draft::from_value);
        }
        Ok(config)
    }

    /// Themes, volume names and recipes are written first, so the configuration never drops them
    /// before they are saved.
    pub fn write_to_path(path: &std::path::Path, config: &AppConfig) -> Result<(), CommandError> {
        let themes = ThemesFile {
            themes: config.custom_themes.clone(),
        };
        write_json(&Self::themes_path(path), &themes)?;
        // No file until a volume is named; once there, it records removals too.
        let volumes = Self::volumes_path(path);
        if !config.volume_names.is_empty() || volumes.exists() {
            let names = VolumesFile {
                names: config.volume_names.clone(),
            };
            write_json(&volumes, &names)?;
        }
        let recipes = Self::recipes_path(path);
        if !config.rename_recipes.is_empty() || config.rename_draft.is_some() || recipes.exists() {
            let draft = config.rename_draft.as_ref();
            let file = RecipesFile {
                recipes: config.rename_recipes.clone(),
                draft: draft.and_then(|draft| serde_json::to_value(draft).ok()),
            };
            write_json(&recipes, &file)?;
        }
        write_json(path, config)
    }
}

/// A file kept beside the configuration, `None` when absent. The settings do not depend
/// on it: one that holds something else is set aside, as the next write would replace it, and
/// the settings load without its content. One that cannot be set aside is an error, after
/// which nothing is written.
fn read_side_file<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<Option<T>, CommandError> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(CommandError::IoError(error.to_string())),
    };
    // Editors may save a byte order mark, which JSON does not allow.
    let text = content
        .strip_prefix("\u{feff}".as_bytes())
        .unwrap_or(&content);
    match serde_json::from_slice::<T>(text) {
        Ok(file) => Ok(Some(file)),
        Err(error) => {
            log::warn!("{} is unreadable and set aside: {error}", path.display());
            set_aside(path, &content).map_err(|error| CommandError::IoError(error.to_string()))?;
            Ok(None)
        }
    }
}

/// Keeps the file at `path`, which holds `content`, under a name ending in `.invalid`, without
/// replacing another one set aside before. In a folder closed to writing it stays: nothing can
/// be saved over it either.
fn set_aside(path: &std::path::Path, content: &[u8]) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut free = None;
    // Bounded: a disk may fail to read any of them.
    for number in 1..=100 {
        let aside = path.with_file_name(match number {
            1 => format!("{name}.invalid"),
            _ => format!("{name}.{number}.invalid"),
        });
        match fs::read(&aside) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                free = Some(aside);
                break;
            }
            Ok(kept) if kept == content => return Ok(()),
            _ => {}
        }
    }
    let aside = free.ok_or_else(|| std::io::Error::other("No name left to set it aside"))?;
    if fs::rename(path, &aside).is_ok() {
        return Ok(());
    }
    // A program holding the file refuses its renaming, not its reading.
    let mut copy = match tempfile::NamedTempFile::new_in(path.parent().unwrap_or(path)) {
        Ok(copy) => copy,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
            ) =>
        {
            log::warn!("{} stays in place: {error}", path.display());
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    std::io::Write::write_all(&mut copy, content)?;
    copy.as_file().sync_all()?;
    copy.persist_noclobber(&aside)?;
    Ok(())
}

/// The configuration in `content`. A field of the wrong type no longer costs every setting:
/// it takes its default, and the file as found is kept beside as `config.json.invalid`.
/// Text that is not a JSON object is still refused.
fn parse_config(content: &str, path: &std::path::Path) -> Result<AppConfig, CommandError> {
    let error = match serde_json::from_str(content) {
        Ok(config) => return Ok(config),
        Err(error) => CommandError::Other(error.to_string()),
    };
    let Ok(serde_json::Value::Object(fields)) = serde_json::from_str::<serde_json::Value>(content)
    else {
        return Err(error);
    };
    let mut kept = serde_json::Map::new();
    let mut dropped = Vec::new();
    for (key, value) in fields {
        kept.insert(key.clone(), value);
        if serde_json::from_value::<AppConfig>(serde_json::Value::Object(kept.clone())).is_err() {
            kept.remove(&key);
            dropped.push(key);
        }
    }
    let config = serde_json::from_value(serde_json::Value::Object(kept)).map_err(|_| error)?;
    log::warn!("config.json fields reset to their default: {dropped:?}");
    if let Err(error) = fs::copy(path, path.with_file_name("config.json.invalid")) {
        log::warn!("Cannot keep a copy of config.json: {error}");
    }
    Ok(config)
}

#[derive(Serialize, Deserialize)]
struct ThemesFile {
    #[serde(default)]
    themes: Vec<crate::models::custom_theme::CustomTheme>,
}

#[derive(Serialize, Deserialize)]
struct RecipesFile {
    #[serde(default)]
    recipes: Vec<SavedRecipe>,
    /// Read apart from the recipes: a draft another version wrote loses only itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct VolumesFile {
    #[serde(default)]
    names: std::collections::BTreeMap<String, String>,
}

/// Replace only after the complete file has been written successfully.
fn write_json(path: &std::path::Path, value: &impl Serialize) -> Result<(), CommandError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| CommandError::Other(e.to_string()))?;
    // Every save writes both files: one already holding these bytes, as the
    // themes mostly do, is not replaced and synced again.
    if fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    fs::create_dir_all(parent).map_err(|e| CommandError::IoError(e.to_string()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| CommandError::IoError(e.to_string()))?;
    std::io::Write::write_all(&mut temporary, &bytes)
        .map_err(|e| CommandError::IoError(e.to_string()))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| CommandError::IoError(e.to_string()))?;
    // An antivirus or a backup tool briefly holding the file refuses its replacement.
    for attempt in 0.. {
        match temporary.persist(path) {
            Ok(_) => break,
            Err(error)
                if attempt < 4 && error.error.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                temporary = error.file;
                std::thread::sleep(std::time::Duration::from_millis(50 << attempt));
            }
            Err(error) => return Err(CommandError::IoError(error.error.to_string())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::preferences::{Language, ThemeId};

    #[test]
    fn fresh_configuration_detects_language_and_preserves_saved_choices() {
        for language in Language::ALL {
            let config = AppConfig::for_system_locale(Some(language.as_str()));
            assert_eq!(config.language, language.as_str());
        }
        for locale in [None, Some(""), Some("pt-BR")] {
            assert_eq!(AppConfig::for_system_locale(locale).language, "en");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        for language in Language::ALL {
            let config = AppConfig::for_system_locale(Some(language.as_str()));
            ConfigManager::write_to_path(&path, &config).unwrap();
            assert_eq!(
                ConfigManager::read_from_path(&path).unwrap().language,
                language.as_str()
            );
        }
    }

    #[test]
    fn older_configs_have_defaults_and_legacy_identifiers_still_resolve() {
        let missing: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.theme, "dark");
        assert_eq!(missing.language, "fr");
        assert_eq!(missing.ui_rem_size, 16);
        assert!(!missing.use_system_icons);
        assert!(!missing.show_checkboxes);
        assert!(!missing.show_action_bar);
        assert_eq!(missing.action_bar_size, 0);
        assert!(!missing.sync_sidebar_with_path);
        let legacy: AppConfig =
            serde_json::from_str(r#"{"theme":"oxyde-light","language":"en-US"}"#).unwrap();
        assert_eq!(ThemeId::from_id(&legacy.theme), ThemeId::Light);
        assert_eq!(Language::from_id(&legacy.language), Language::English);
        assert_eq!(ThemeId::from_id(""), ThemeId::Dark);
        assert_eq!(ThemeId::from_id("unknown"), ThemeId::Dark);
        assert_eq!(Language::from_id("de-DE"), Language::German);
        assert_eq!(Language::from_id("unknown"), Language::French);
    }

    #[test]
    fn unknown_options_are_discarded_without_losing_current_view_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let retired = serde_json::json!({
            "font_size": 22,
            "layout": "dual",
            "group_by_date": true,
            "first_launch": false,
            "trash_drive_settings": [{"drive_path": "C:\\", "max_size_mb": 128, "use_trash": true}],
            "future_option": {"enabled": true},
        });
        let current = serde_json::json!({
            "workspace_state": {"sidebar_collapsed": true, "layout": {"kind": "pane"}},
            "duplicate_search_options": [true, false, true],
            "duplicate_search_window_size": [900.0, 650.0],
        });
        let defaults = serde_json::to_value(AppConfig::default()).unwrap();
        for (key, _) in retired.as_object().unwrap() {
            assert!(defaults.get(key).is_none());
        }
        let mut input = retired.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(current.as_object().unwrap().clone());
        fs::write(&path, serde_json::to_vec(&input).unwrap()).unwrap();
        let mut config = ConfigManager::read_from_path(&path).unwrap();
        assert_eq!(config.ui_rem_size, 16);
        config.ui_rem_size = 24;
        config.theme = "light".into();

        for reset in [false, true] {
            if reset {
                config.reset_preferences();
            }
            ConfigManager::write_to_path(&path, &config).unwrap();
            let written: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            for (key, _) in retired.as_object().unwrap() {
                assert!(written.get(key).is_none());
            }
            for (key, value) in current.as_object().unwrap() {
                assert_eq!(written.get(key), Some(value));
            }
            config = ConfigManager::read_from_path(&path).unwrap();
            assert_eq!(config.ui_rem_size, if reset { 16 } else { 24 });
            assert_eq!(config.theme, if reset { "dark" } else { "light" });
        }
    }

    #[test]
    fn preferences_survive_reload_without_discarding_other_options() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"theme":"oxyde-dark","language":"fr","ui_rem_size":18,"duplicate_search_options":[false,true,true]}"#).unwrap();
        let mut config = ConfigManager::read_from_path(&path).unwrap();
        config.operations_list_width = Some(19.25);
        config.ui_rem_size = 20;
        config.date_format = "ISO".into();
        for (theme, language) in [
            (ThemeId::Light, Language::English),
            (ThemeId::Dark, Language::French),
            (ThemeId::Light, Language::German),
            (ThemeId::Dark, Language::Spanish),
            (ThemeId::Dark, Language::Italian),
        ] {
            config.theme = theme.as_str().into();
            config.language = language.as_str().into();
            config.use_system_icons = theme == ThemeId::Light;
            config.show_checkboxes = theme == ThemeId::Light;
            config.show_action_bar = theme == ThemeId::Light;
            config.action_bar_size = 2;
            config.show_network = theme == ThemeId::Light;
            config.sync_sidebar_with_path = theme == ThemeId::Light;
            config.default_turbo_mode = theme == ThemeId::Light;
            ConfigManager::write_to_path(&path, &config).unwrap();
            config = ConfigManager::read_from_path(&path).unwrap();
            assert_eq!(ThemeId::from_id(&config.theme), theme);
            assert_eq!(Language::from_id(&config.language), language);
            assert_eq!(config.default_turbo_mode, theme == ThemeId::Light);
            assert_eq!(config.use_system_icons, theme == ThemeId::Light);
            assert_eq!(config.show_checkboxes, theme == ThemeId::Light);
            assert_eq!(config.show_action_bar, theme == ThemeId::Light);
            assert_eq!(config.action_bar_size, 2);
            assert_eq!(config.sync_sidebar_with_path, theme == ThemeId::Light);
            assert_eq!(config.ui_rem_size, 20);
            assert_eq!(config.date_format, "ISO");
            assert_eq!(config.show_network, theme == ThemeId::Light);
            assert_eq!(config.operations_list_width, Some(19.25));
            assert_eq!(
                config.duplicate_search_options,
                Some(serde_json::json!([false, true, true]))
            );
        }
    }

    #[test]
    fn corrupt_config_is_reported_and_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "{broken").unwrap();
        assert!(ConfigManager::read_from_path(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        assert_eq!(
            ConfigManager::read_from_path(&dir.path().join("missing"))
                .unwrap()
                .language,
            crate::models::preferences::Language::from_system_locale(
                oxyde_platform_api::platform::platform()
                    .interface_locale()
                    .as_deref()
            )
            .as_str()
        );
    }
}

#[cfg(test)]
#[path = "config/tests/tool_placements.rs"]
mod tool_placement_tests;

#[cfg(test)]
#[path = "config/tests/themes.rs"]
mod theme_tests;

#[cfg(test)]
#[path = "config/tests/volume_names.rs"]
mod volume_name_tests;

#[cfg(test)]
#[path = "config/tests/archive_format.rs"]
mod archive_format_tests;

#[cfg(test)]
#[path = "config/tests/recovery.rs"]
mod recovery_tests;
