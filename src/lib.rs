pub mod app_paths;
pub mod commands;
pub mod models;
pub mod platform;
mod preview_readers;
pub mod systems;
mod thumbnail_readers;
pub mod utils;

/// Assemble the interactive process and its auxiliary modes before dispatch.
pub fn install() {
    platform::install();
    thumbnail_readers::install();
    systems::archive_operations::install();
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    crate::install();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod native_tests;
