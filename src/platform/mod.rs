pub use oxyde_platform_api::platform::*;
#[cfg(target_os = "linux")]
pub(crate) use oxyde_platform_linux::platform::archive_platform;
#[cfg(target_os = "linux")]
pub use oxyde_platform_linux::platform::{install, install_archive, platform, NativePlatform};
#[cfg(windows)]
pub use oxyde_platform_windows::platform::{
    clipboard, icons, install, network, platform, run_folder_launcher,
    run_format_helper_if_requested, worker_test_support, NativePlatform, ShellNewEntry,
};
pub(crate) use oxyde_worker_runtime::finish_archive_worker_shutdown;
#[cfg(windows)]
pub(crate) use oxyde_worker_runtime::finish_failed_worker_shutdown;

#[cfg(test)]
#[path = "tests/installation.rs"]
mod installation_tests;
#[cfg(test)]
mod thread_priority;
#[cfg(test)]
pub mod video_thumbnail;
