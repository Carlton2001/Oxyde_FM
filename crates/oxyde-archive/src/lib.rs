//! Parent-side archive operations and combined native and virtual namespace.
//!
//! ```
//! use oxyde_archive::commands::archive::is_archive;
//! assert!(is_archive(std::path::Path::new("backup.zip")));
//! ```
pub mod commands;
pub mod systems;
pub mod utils;
use oxyde_fs::models;
use oxyde_platform_api::app_paths;
mod platform;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    systems::archive_operations::install();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod native_tests;
