#[cfg(target_os = "linux")]
pub use oxyde_platform_linux::preview_protocol::*;
#[cfg(windows)]
pub use oxyde_platform_windows::preview_protocol::*;
