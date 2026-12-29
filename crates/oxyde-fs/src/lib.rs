//! Native file operations, scheduling, publication and history.
//! Install the platform and the [archive service](systems::file_ops::archives::install)
//! once before queuing work. The native engine never opens archive members itself.
//!
//! ```
//! use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};
//! let op = FileOperation::new(FileOpType::Copy, vec!["a".into()], Some("b".into()), None);
//! assert_eq!(op.sources.len(), 1);
//! ```
pub mod commands;
pub mod models;
pub mod systems;
pub use oxyde_platform_api::app_paths;

mod platform;

mod utils {
    pub use oxyde_core::utils::{compare_natural, device_media, path_security, portable_path};
    pub use oxyde_platform_api::utils::{archive, hardware, path_text, visibility};
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    systems::file_ops::archives::install(&systems::file_ops::archives::WithoutArchives);
}

#[cfg(test)]
#[path = "tests/closed_folder.rs"]
mod closed_folder;

#[cfg(all(test, windows))]
#[path = "tests/mod.rs"]
mod native_tests;
