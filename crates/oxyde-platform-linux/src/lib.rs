//! Linux services, resources and confined worker transports.
#![cfg(target_os = "linux")]

pub mod platform;
#[path = "../../platform-native/preview_protocol.rs"]
pub mod preview_protocol;
use oxyde_platform_api::{app_paths, commands, systems};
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
        archive, compare_natural, device_media, disk_image, file_dates, open_regular, path_text,
    };
    pub use oxyde_platform_api::utils::{archive_io_protocol, change_signal};
}
#[cfg(test)]
#[path = "../../platform-native/contract_tests/mod.rs"]
mod contract_tests;
#[cfg(test)]
mod volume_format;
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    platform::install();
}
