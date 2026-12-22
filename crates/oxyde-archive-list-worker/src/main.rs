//! No UI, WinRT, Shell or media imports in the LPAC loader's dependency graph.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod archive_handle_worker;
#[cfg(target_os = "linux")]
mod archive_worker;

fn main() {
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install_archive();
    #[cfg(target_os = "windows")]
    archive_handle_worker::run_if_requested();
    #[cfg(target_os = "linux")]
    archive_worker::run_if_requested();
}
