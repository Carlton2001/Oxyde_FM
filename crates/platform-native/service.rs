use super::*;
pub(super) struct Target(pub(super) &'static dyn NativePlatform);
impl Installed for Target {
    fn service(&self) -> &dyn Platform {
        self.0
    }
}

/// The same service, specialized for the buffers used by the consumers.
pub fn platform() -> &'static dyn NativePlatform {
    (installed() as &dyn std::any::Any)
        .downcast_ref::<Target>()
        .expect("unexpected native platform")
        .0
}

pub(super) fn audio_cover(
    service: &dyn Platform,
    path: &std::path::Path,
    thumbnail: bool,
) -> std::io::Result<Option<image::RgbaImage>> {
    use crate::utils::preview_protocol::{self, Limits, Reply};
    let side = if thumbnail { 128 } else { 512 };
    let bytes = service.run_preview_worker(
        if thumbnail {
            "audio-cover-thumbnail"
        } else {
            "audio-cover"
        },
        path,
    )?;
    match preview_protocol::decode_with(
        &bytes,
        Limits {
            pixels: (side * side * 4) as usize,
            side,
        },
    )? {
        Reply::Images { mut frames, .. } if frames.len() == 1 => {
            Ok(Some(frames.remove(0).into_buffer()))
        }
        Reply::Text(text) if text.is_empty() => Ok(None),
        Reply::Error { detail, .. } => Err(std::io::Error::other(detail)),
        _ => Err(std::io::Error::other("Invalid audio cover reply")),
    }
}
