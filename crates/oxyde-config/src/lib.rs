//! Settings, user themes, volume names and saved rename recipes, read and written in the
//! configuration directory that `oxyde_platform_api::app_paths` resolved. Each side file
//! is written before `config.json`; an unreadable one is set aside, and a field of the
//! wrong type takes its default. Profiles written by earlier versions stay readable.
//!
//! ```
//! use oxyde_config::models::{AppConfig, ConfigManager};
//! let folder = tempfile::tempdir().unwrap();
//! let path = folder.path().join("config.json");
//! let mut config = AppConfig::default();
//! config.show_hidden = true;
//! ConfigManager::write_to_path(&path, &config).unwrap();
//! assert!(ConfigManager::read_from_path(&path).unwrap().show_hidden);
//! ```
pub mod models;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(target_os = "windows")]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
}
