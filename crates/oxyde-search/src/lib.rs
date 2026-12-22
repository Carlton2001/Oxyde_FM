//! Name, content and duplicate searches.
//!
//! ```
//! use oxyde_search::commands::search::AdvancedSearchOptions;
//! assert!(AdvancedSearchOptions::default().validate().is_ok());
//! ```
pub mod commands {
    pub mod duplicates;
    pub mod search;
    use oxyde_archive::commands::archive;
    #[cfg(all(test, windows))]
    use oxyde_archive::commands::io;
    #[cfg(test)]
    use oxyde_archive_codec::commands::archive_io_codec;
}

mod models {
    #[cfg(test)]
    pub(crate) use oxyde_core::models::error;
    pub(crate) use oxyde_platform_api::models::*;
}

mod utils {
    #[cfg(test)]
    pub(crate) use oxyde_archive_protocol::utils::archive_io_protocol;
    pub(crate) use oxyde_core::utils::{char_is_mark, legacy_text, open_regular, remove_accents};
    pub(crate) use oxyde_platform_api::utils::{archive, hardware, path_text, visibility};
}

mod platform {
    pub use oxyde_platform_api::platform::*;
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) use oxyde_platform_linux::platform::fixtures;
    #[cfg(all(test, windows))]
    pub(crate) use oxyde_platform_windows::platform::fixtures;
}
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    oxyde_archive::systems::archive_operations::install();
}
