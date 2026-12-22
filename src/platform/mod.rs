pub use oxyde_platform_api::platform::*;
#[cfg(target_os = "linux")]
pub use oxyde_platform_linux::platform::{install, install_archive, platform, NativePlatform};
#[cfg(windows)]
pub use oxyde_platform_windows::platform::{
    clipboard, icons, install, network, platform, run_format_helper_if_requested,
    worker_test_support, NativePlatform, ShellNewEntry,
};
