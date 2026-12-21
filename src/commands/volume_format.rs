pub use oxyde_platform_api::commands::volume_format::*;
#[cfg(windows)]
pub use oxyde_platform_windows::commands::volume_format::{capacity, fat32};
#[cfg(all(test, target_os = "linux"))]
#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/capacity.rs"]
pub mod capacity;
#[cfg(all(test, target_os = "linux"))]
#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/fat32.rs"]
pub mod fat32;
