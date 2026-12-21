//! Bounded decoding for thumbnails and embedded Office previews.
use image::RgbaImage;
use oxyde_core::models::CommandError;
use oxyde_preview_protocol::thumbnails::{ThumbnailDecodeLimits, THUMB_SIZE};
use std::fs;

const OFFICE_DECODE_LIMITS: ThumbnailDecodeLimits = ThumbnailDecodeLimits {
    encoded_bytes: 8 * 1024 * 1024,
    side: 4096,
    alloc_bytes: 64 * 1024 * 1024,
};

pub fn encoded_thumbnail_limit_error(policy: ThumbnailDecodeLimits) -> CommandError {
    CommandError::Other(format!(
        "Thumbnail image exceeds the encoded size limit ({} bytes)",
        policy.encoded_bytes
    ))
}

pub fn decode_thumbnail_image(
    input: &mut dyn std::io::Read,
    policy: ThumbnailDecodeLimits,
    format: Option<image::ImageFormat>,
) -> Result<image::DynamicImage, CommandError> {
    use std::io::Read;
    let mut data = Vec::new();
    // Bound actual bytes read as well as metadata: the source may grow after opening,
    // and Office readers decompress ZIP entries with no filesystem length to trust.
    input
        .take(policy.encoded_bytes + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > policy.encoded_bytes {
        return Err(encoded_thumbnail_limit_error(policy));
    }
    // Icons are small: the file is kept to read the mask of a legacy entry.
    let icon = data.starts_with(&[0, 0, 1, 0]).then(|| data.clone());
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data));
    if let Some(format) = format {
        reader.set_format(format);
    } else {
        reader = reader.with_guessed_format()?;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(policy.side);
    limits.max_image_height = Some(policy.side);
    // image enforces output size, but internal decoder allocations are best effort.
    // This is not a bound on process memory, especially with concurrent previews.
    limits.max_alloc = Some(policy.alloc_bytes);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| CommandError::Other(error.to_string()))?;
    Ok(match icon {
        Some(icon) => {
            crate::utils::image_preview_decode::ico_mask::apply_legacy_mask(&icon, decoded)
        }
        None => decoded,
    })
}

fn decode_office_thumbnail(mut reader: impl std::io::Read) -> Result<RgbaImage, CommandError> {
    let image = decode_thumbnail_image(&mut reader, OFFICE_DECODE_LIMITS, None)?;
    let image = image.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8();
    #[cfg(target_os = "windows")]
    let image = {
        let mut image = image;
        for pixel in image.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        image
    };
    Ok(image)
}

pub fn get_office_thumbnail_uncached(path: String) -> Result<RgbaImage, CommandError> {
    let file = fs::File::open(oxyde_core::utils::path_text::decode(&path))
        .map_err(|error| CommandError::IoError(error.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| CommandError::Other(error.to_string()))?;
    // A damaged first candidate gives way to the next.
    #[cfg(windows)]
    let failure = CommandError::Other("No office thumbnail".to_string());
    #[cfg(not(windows))]
    let mut failure = CommandError::Other("No office thumbnail".to_string());
    for name in ["docProps/thumbnail.jpeg", "Thumbnails/thumbnail.png"] {
        if let Ok(entry) = archive.by_name(name) {
            match decode_office_thumbnail(entry) {
                Ok(image) => return Ok(image),
                // The Windows Shell fallback historically hides the decoder's error.
                #[cfg(windows)]
                Err(_) => continue,
                #[cfg(not(windows))]
                Err(error) => failure = error,
            }
        }
    }
    Err(failure)
}

pub fn get_office_text_preview_local(path: String) -> Result<String, CommandError> {
    let source = &oxyde_core::utils::path_text::decode(&path);
    let file = fs::File::open(source).map_err(|error| CommandError::IoError(error.to_string()))?;
    crate::utils::office_preview::text(
        file,
        source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or(""),
    )
}

#[cfg(test)]
#[path = "thumbnails/tests/office_thumbnail_security_tests.rs"]
mod office_thumbnail_security_tests;
