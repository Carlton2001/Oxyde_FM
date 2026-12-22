//! The volume checks and FAT32 writer of Windows call no system API: tested here too.
//! Only the Windows formatter seeds them, hence the unused entry points.
#![allow(dead_code)]
pub use oxyde_platform_api::commands::volume_format::*;
#[path = "../../oxyde-platform-windows/src/commands/volume_format/capacity.rs"]
mod capacity;
#[path = "../../oxyde-platform-windows/src/commands/volume_format/fat32.rs"]
mod fat32;
