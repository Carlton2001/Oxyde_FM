//! Platform contracts and process storage shared by Oxyde and its helpers.
//!
//! A process installs its native platform (`install()` of the native package) before
//! any call to `platform()`, which panics otherwise. It calls
//! `app_paths::initialize()` before using application folders.
//!
//! ```
//! use oxyde_platform_api::commands::volume_format::{FileSystem, check_label};
//! assert!(check_label(FileSystem::Fat32, "a.b").is_err());
//! ```
pub mod app_paths;
pub mod commands {
    pub mod io;
    pub mod ops;
    pub mod volume_format;
}
pub mod systems {
    pub mod copy_diagnostics;
    pub mod copy_durability;
    pub mod copy_stages;
    pub mod kept_handles;
    pub mod path_parents;
    pub mod quick_access_watcher;
}
pub mod utils {
    #[cfg(feature = "archive-workers")]
    pub mod archive_io_protocol;
    #[cfg(feature = "archive-workers")]
    pub mod archive_security;
    pub mod visibility;
    pub use oxyde_core::utils::{archive, path_text, portable_path};
    use std::fs::Metadata;
    pub mod hardware {
        pub fn is_network_path(path: &std::path::Path) -> bool {
            crate::platform::platform().is_network_path(path)
        }

        pub fn get_physical_disk_id(path: &std::path::Path) -> u64 {
            crate::platform::platform().volumes().physical_disk_id(path)
        }

        pub fn is_ssd(path: &std::path::Path) -> bool {
            crate::platform::platform().volumes().is_ssd(path)
        }

        pub fn is_internal_ssd(path: &std::path::Path) -> bool {
            crate::platform::platform().volumes().is_internal_ssd(path)
        }
    }

    /// Returns (is_hidden, is_system, is_reparse_point) attributes from metadata
    pub fn get_file_attributes(metadata: &Metadata, file_name: &str) -> (bool, bool, bool) {
        crate::platform::platform().file_attributes(metadata, file_name)
    }

    pub use oxyde_core::utils::change_signal;
}

pub mod models {
    pub mod file_entry;
    pub mod transaction;
    pub use file_entry::*;
    pub use oxyde_core::models::{application::ApplicationChoice, permissions, CommandError};
}
pub mod platform;
