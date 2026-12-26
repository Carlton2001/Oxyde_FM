//! Windows services, resources and confined worker transports.
#![cfg(target_os = "windows")]

pub mod platform;
#[path = "../../platform-native/preview_protocol.rs"]
pub mod preview_protocol;
use oxyde_platform_api::{app_paths, systems};
pub mod commands {
    pub use oxyde_platform_api::commands::{io, ops};
    pub mod volume_format;
}
mod models {
    pub use oxyde_core::models::{
        application::{ApplicationFit, ApplicationIcon},
        error,
    };
    pub use oxyde_platform_api::models::*;
}
mod utils {
    pub use crate::preview_protocol;
    pub use oxyde_archive_protocol::utils::{archive_io_failure, archive_listing_protocol};
    pub use oxyde_core::utils::{
        archive, device_media, disk_image, path_security, path_text, portable_path, remove_accents,
    };
    pub use oxyde_platform_api::utils::{archive_io_protocol, archive_security, change_signal};
}
#[cfg(test)]
#[path = "../../platform-native/contract_tests/mod.rs"]
mod contract_tests;
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    platform::install();
}
