//! Platform contracts and process storage shared by Oxyde and its helpers.
//!
//! ```
//! use oxyde_platform_api::commands::volume_format::{FileSystem, check_label};
//! assert!(check_label(FileSystem::Fat32, "a.b").is_err());
//! ```
pub mod app_paths;
pub mod commands {
    pub mod ops;
    pub mod volume_format;
}
pub mod systems {
    pub mod copy_diagnostics;
    pub mod copy_stages;
    pub mod quick_access_watcher;
}
pub mod utils {
    pub mod archive_io_protocol;
    pub use oxyde_core::utils::change_signal;
}
