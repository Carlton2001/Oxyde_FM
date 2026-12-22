//! The platform contract with the image buffers of the interface. Oxyde installs the
//! implementation of its system before any view exists.
use super::preview_protocol::Reply;
pub use oxyde_platform_api::platform::*;

pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;

pub fn platform() -> &'static dyn MediaPlatform<image::RgbaImage, Reply> {
    media_platform()
}
