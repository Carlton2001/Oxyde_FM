pub mod app_paths;
pub mod commands;
pub mod models;
pub mod platform;
pub mod systems;
pub mod utils;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    platform::install();
    systems::archive_operations::install();
}
