//! The platform contract with the image buffers of the interface. Oxyde installs the
//! implementation of its system before any view exists.
use super::preview_protocol::Reply;
pub use oxyde_platform_api::platform::*;

pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;

pub fn platform() -> &'static dyn MediaPlatform<image::RgbaImage, Reply> {
    media_platform()
}

#[cfg(test)]
#[path = "../../platform-native/built_binary.rs"]
pub(crate) mod built_binary;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use oxyde_platform_linux::platform::fixtures;
#[cfg(all(test, windows))]
pub(crate) use oxyde_platform_windows::platform::fixtures;
#[cfg(test)]
mod thumbnails;
#[cfg(all(test, windows))]
// Thumbnail fixtures only create junctions. Archive tests also retarget them.
#[allow(dead_code, unused_imports)]
#[path = "../../platform-native/windows_reparse_tests.rs"]
pub(crate) mod windows_reparse_tests;
