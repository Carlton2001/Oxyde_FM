use super::{AppConfig, ConfigManager};
use crate::models::custom_theme::CustomTheme;
use crate::models::preferences::ThemeId;

fn theme(id: &str) -> CustomTheme {
    CustomTheme::new(
        id.into(),
        "Mine".into(),
        ThemeId::Dark,
        [0x101010, 0x202020, 0x303030, 0x404040, 0xf0f0f0, 0x3080ff],
    )
}

#[test]
fn custom_themes_live_outside_the_configuration_and_survive_its_removal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let config = AppConfig {
        custom_themes: vec![theme("theme-1")],
        ..AppConfig::default()
    };
    ConfigManager::write_to_path(&path, &config).unwrap();
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("custom_themes"));
    assert!(ConfigManager::themes_path(&path).exists());

    std::fs::remove_file(&path).unwrap();
    let restored = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(restored.custom_themes, config.custom_themes);
}

#[test]
fn themes_stored_in_older_configurations_move_to_their_own_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let legacy =
        serde_json::json!({"theme": "custom:theme-1", "custom_themes": [theme("theme-1")]});
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let config = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(config.custom_themes, vec![theme("theme-1")]);

    ConfigManager::write_to_path(&path, &config).unwrap();
    std::fs::write(&path, "{}").unwrap();
    assert_eq!(
        ConfigManager::read_from_path(&path).unwrap().custom_themes,
        vec![theme("theme-1")]
    );
}

#[test]
fn a_corrupt_themes_file_is_set_aside_and_the_settings_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"show_hidden": true}"#).unwrap();
    let themes = ConfigManager::themes_path(&path);
    std::fs::write(&themes, "{broken").unwrap();
    let config = ConfigManager::read_from_path(&path).unwrap();
    assert!(config.show_hidden);
    assert!(config.custom_themes.is_empty());
    // The user's file is kept, not replaced by the next write.
    assert_eq!(
        std::fs::read_to_string(themes.with_file_name("themes.json.invalid")).unwrap(),
        "{broken"
    );
    ConfigManager::write_to_path(&path, &config).unwrap();
    assert_eq!(
        std::fs::read_to_string(themes.with_file_name("themes.json.invalid")).unwrap(),
        "{broken"
    );
}

#[test]
fn unchanged_files_are_not_replaced_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut config = AppConfig {
        custom_themes: vec![theme("theme-1")],
        ..AppConfig::default()
    };
    ConfigManager::write_to_path(&path, &config).unwrap();
    let themes = ConfigManager::themes_path(&path);
    // A read-only file would refuse its replacement on Windows.
    let mut permissions = std::fs::metadata(&themes).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&themes, permissions.clone()).unwrap();
    config.show_hidden = !config.show_hidden;
    ConfigManager::write_to_path(&path, &config).unwrap();
    assert_eq!(
        ConfigManager::read_from_path(&path).unwrap().show_hidden,
        config.show_hidden
    );
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&themes, permissions).unwrap();
}

#[test]
fn saved_recipes_survive_a_reset_and_the_configuration_s_removal() {
    use oxyde_rename::commands::batch_rename::{Action, Draft, Recipe, Rule, SavedRecipe};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut config = AppConfig {
        rename_recipes: vec![SavedRecipe {
            name: "Mine".into(),
            recipe: Recipe::new(vec![Rule::new(Action::Lowercase)]),
        }],
        ..AppConfig::default()
    };
    config.rename_draft = Some(Draft {
        recipe: Recipe::new(vec![Rule::new(Action::Uppercase)]),
        name: None,
        number_duplicates: true,
    });
    let saved = config.rename_recipes.clone();
    let draft = config.rename_draft.clone();
    config.reset_preferences();
    ConfigManager::write_to_path(&path, &config).unwrap();
    std::fs::remove_file(&path).unwrap();
    let restored = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(restored.rename_recipes, saved);
    assert_eq!(restored.rename_draft, draft);
}

#[test]
fn a_draft_this_version_cannot_read_loses_only_itself() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let recipes = ConfigManager::recipes_path(&path);
    let json = r#"{"recipes":[{"name":"Mine","recipe":{"version":1,"scope":"stem","rules":[]}}],
        "draft":{"recipe":{"version":2,"scope":"stem","rules":[],"later":true}}}"#;
    std::fs::write(&recipes, json).unwrap();
    let config = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(config.rename_recipes.len(), 1);
    assert_eq!(config.rename_draft, None);
}

#[test]
fn only_a_new_configuration_follows_the_system() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    assert!(
        ConfigManager::read_from_path(&path)
            .unwrap()
            .theme_follows_system
    );
    std::fs::write(&path, r#"{"theme": "github-dark"}"#).unwrap();
    let existing = ConfigManager::read_from_path(&path).unwrap();
    assert!(!existing.theme_follows_system);
    assert_eq!(existing.theme, "github-dark");
}

#[test]
fn a_themes_file_with_a_byte_order_mark_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let themes = ConfigManager::themes_path(&path);
    let mut content = "\u{feff}".as_bytes().to_vec();
    let file = serde_json::json!({"themes": [theme("theme-1")]});
    content.extend(serde_json::to_vec(&file).unwrap());
    std::fs::write(&themes, content).unwrap();
    let config = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(config.custom_themes, [theme("theme-1")]);
    assert!(themes.exists());
}

#[test]
fn files_in_another_encoding_are_all_set_aside_and_the_settings_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"show_hidden": true}"#).unwrap();
    let themes = ConfigManager::themes_path(&path);
    // `é` and `è` as Latin-1 writes them.
    let broken = [&b"{\"themes\": \"\xe9\"}"[..], b"{\"themes\": \"\xe8\"}"];
    for content in broken {
        std::fs::write(&themes, content).unwrap();
        assert!(ConfigManager::read_from_path(&path).unwrap().show_hidden);
        assert!(!themes.exists());
    }
    for (name, content) in ["themes.json.invalid", "themes.json.2.invalid"]
        .into_iter()
        .zip(broken)
    {
        assert_eq!(std::fs::read(themes.with_file_name(name)).unwrap(), content);
    }
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_copied_aside_or_nothing_loads() {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ: u32 = 1;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let themes = ConfigManager::themes_path(&path);
    std::fs::write(&themes, "{broken").unwrap();
    // Neither its renaming nor its replacement is then allowed.
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&themes)
        .unwrap();
    for _ in 0..2 {
        assert!(ConfigManager::read_from_path(&path).is_ok());
    }
    let kept: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(kept, ["themes.json", "themes.json.invalid"]);
    let aside = themes.with_file_name("themes.json.invalid");
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "{broken");
}

#[cfg(unix)]
#[test]
fn a_broken_file_in_a_folder_closed_to_writing_costs_no_setting() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"show_hidden": true}"#).unwrap();
    let themes = ConfigManager::themes_path(&path);
    std::fs::write(&themes, "{broken").unwrap();
    let close = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(dir.path(), mode).unwrap()
    };
    close(0o555);
    // Root writes there all the same.
    let closed = std::fs::write(dir.path().join("probe"), "").is_err();
    let config = ConfigManager::read_from_path(&path);
    close(0o755);
    assert!(config.unwrap().show_hidden);
    if closed {
        assert_eq!(std::fs::read_to_string(themes).unwrap(), "{broken");
    }
}
