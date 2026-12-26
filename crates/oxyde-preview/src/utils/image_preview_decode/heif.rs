//! HEIC photos, those of an iPhone first. AVIF, which has the same container, is not decoded.
use super::{byte_len, check_source, Policy, PreviewError};
use heifer::{Error, Image, Options};
use image::{DynamicImage, RgbaImage};

/// The largest side of a grid thumbnail, for which the one a photo holds is enough.
const THUMBNAIL_SIDE: u32 = 128;
/// Thumbnails are already made several at a time, each in its worker.
const THREADS: usize = 4;

/// `image` knows none of the files that start this way, except AVIF.
pub(super) fn is_heif(data: &[u8]) -> bool {
    data.get(4..8) == Some(b"ftyp")
}

/// The photo upright, in sRGB: whole, or its thumbnail for the grid. The largest `policy`
/// allows takes about 300 MB, where the workers have 512.
pub(super) fn decode(data: &[u8], policy: Policy) -> Result<DynamicImage, PreviewError> {
    let info = heifer::read_info(data).map_err(failure)?;
    let (width, height) = (info.width, info.height);
    check_source(width, height, byte_len(width, height)?, policy)?;
    let thumbnail = policy.output_side <= THUMBNAIL_SIDE;
    let options = Options::new()
        .with_max_threads(if thumbnail { 1 } else { THREADS })
        .with_max_pixels(policy.source_bytes / 4)
        // Colors slightly off are better than no photo.
        .with_fallback_to_coded_color(true);
    if thumbnail {
        if let Some(kept) = kept_thumbnail(data, (width, height), policy.output_side, &options) {
            return pixels(kept);
        }
    }
    pixels(heifer::decode_srgb_rgba8(data, &options).map_err(failure)?)
}

/// The thumbnail in the file, a hundred times quicker to decode than the photo. One smaller
/// than the grid, or framed otherwise than the photo, is left.
fn kept_thumbnail(
    data: &[u8],
    (width, height): (u32, u32),
    side: u32,
    options: &Options,
) -> Option<Image<u8>> {
    let kept = heifer::decode_thumbnail_srgb_rgba8(data, options)
        .inspect_err(|error| log::debug!("HEIC thumbnail ignored: {error}"))
        .ok()??;
    let expected = f64::from(width) / f64::from(height);
    let ratio = f64::from(kept.width) / f64::from(kept.height);
    let same_frame = (ratio / expected - 1.).abs() < 0.02;
    (kept.width.max(kept.height) >= side && same_frame).then_some(kept)
}

fn pixels(image: Image<u8>) -> Result<DynamicImage, PreviewError> {
    RgbaImage::from_raw(image.width, image.height, image.data)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| PreviewError::Decode("Invalid HEIC pixels".into()))
}

fn failure(error: Error) -> PreviewError {
    PreviewError::Decode(error.to_string())
}

#[cfg(test)]
#[path = "tests/heif.rs"]
mod tests;
