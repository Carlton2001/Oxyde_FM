use super::{AppConfig, ConfigManager};

fn named(names: &[(&str, &str)]) -> AppConfig {
    AppConfig {
        volume_names: names
            .iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect(),
        ..AppConfig::default()
    }
}

#[test]
fn volume_names_live_outside_the_configuration_and_survive_a_reset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let config = named(&[("4E723CC1723CAF97", "Windows")]);
    ConfigManager::write_to_path(&path, &config).unwrap();
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("4E723CC1723CAF97"));

    std::fs::remove_file(&path).unwrap();
    let mut restored = ConfigManager::read_from_path(&path).unwrap();
    assert_eq!(restored.volume_names, config.volume_names);
    restored.reset_preferences();
    assert_eq!(restored.volume_names, config.volume_names);
}

#[test]
fn no_volume_file_until_a_volume_is_named_and_removals_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let volumes = ConfigManager::volumes_path(&path);
    ConfigManager::write_to_path(&path, &AppConfig::default()).unwrap();
    assert!(!volumes.exists());

    ConfigManager::write_to_path(&path, &named(&[("BAA0D10BA0D0CECF", "Jeux")])).unwrap();
    assert!(volumes.exists());
    ConfigManager::write_to_path(&path, &AppConfig::default()).unwrap();
    assert!(ConfigManager::read_from_path(&path)
        .unwrap()
        .volume_names
        .is_empty());
}

#[test]
fn a_corrupt_volume_file_is_set_aside_and_the_settings_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"show_hidden": true}"#).unwrap();
    let volumes = ConfigManager::volumes_path(&path);
    std::fs::write(&volumes, "{broken").unwrap();
    let config = ConfigManager::read_from_path(&path).unwrap();
    assert!(config.show_hidden);
    assert!(config.volume_names.is_empty());
    assert_eq!(
        std::fs::read_to_string(volumes.with_file_name("volumes.json.invalid")).unwrap(),
        "{broken"
    );
}
