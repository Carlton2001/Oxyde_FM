//! Bounded image decoding shared by the frontend and the isolated image worker.
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, RgbaImage};
use std::{
    fmt,
    io::{Cursor, Read},
    time::Instant,
};

pub use oxyde_preview_protocol::policy::{
    Policy, GALLERY_POLICY, MAX_NATURAL_SIDE, MAX_SVG_SIDE, POLICY, VIEWER_POLICY,
};

#[derive(Clone, Debug)]
pub enum PreviewError {
    Limit(&'static str),
    Read(String),
    Decode(String),
    Memory(String),
}

impl fmt::Display for PreviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(limit) => write!(formatter, "Image preview exceeds {limit}"),
            Self::Read(error) | Self::Decode(error) | Self::Memory(error) => {
                formatter.write_str(error)
            }
        }
    }
}

pub struct DecodedImage {
    pub frames: Vec<Frame>,
    pub limited: bool,
    /// Intrinsic SVG size: the raster stays large and sharp, the display uses this size.
    pub natural_size: Option<(u32, u32)>,
}

fn svg_natural_size(data: &[u8]) -> Option<(u32, u32)> {
    // usvg resolves units, viewBox and SVGZ; GPUI does not expose the parsed size.
    // Only the size is read: no linked file is opened, no embedded image parsed.
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let size = usvg::Tree::from_data(data, &options).ok()?.size();
    let side = |value: f32| (value.ceil() as u32).clamp(1, MAX_NATURAL_SIDE);
    Some((side(size.width()), side(size.height())))
}

pub fn read_bounded(mut input: impl Read, limit: usize) -> Result<Vec<u8>, PreviewError> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    while data.len() <= limit {
        let requested = chunk.len().min(limit - data.len() + 1);
        let count = input
            .read(&mut chunk[..requested])
            .map_err(|error| PreviewError::Read(error.to_string()))?;
        if count == 0 {
            return Ok(data);
        }
        if count > limit - data.len() {
            return Err(PreviewError::Limit("encoded byte limit"));
        }
        let needed = data.len() + count;
        if needed > data.capacity() {
            let capacity = needed.max(data.capacity().saturating_mul(2)).min(limit);
            data.try_reserve_exact(capacity - data.len())
                .map_err(|error| PreviewError::Memory(error.to_string()))?;
        }
        data.extend_from_slice(&chunk[..count]);
    }
    Err(PreviewError::Limit("encoded byte limit"))
}

fn byte_len(width: u32, height: u32) -> Result<u64, PreviewError> {
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|value| value.checked_mul(4))
        .ok_or(PreviewError::Limit("pixel buffer size"))
}

fn limits(policy: Policy) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(policy.source_side);
    limits.max_image_height = Some(policy.source_side);
    // Decoder internals may ignore max_alloc; output buffers are checked explicitly.
    limits.max_alloc = Some(policy.source_bytes);
    limits
}

fn check_source(width: u32, height: u32, bytes: u64, policy: Policy) -> Result<(), PreviewError> {
    if width == 0
        || height == 0
        || width > policy.source_side
        || height > policy.source_side
        || byte_len(width, height)? > policy.source_bytes
        || bytes > policy.source_bytes
    {
        return Err(PreviewError::Limit(
            "source image dimensions or decoded bytes",
        ));
    }
    Ok(())
}

fn prepare_decoder(decoder: &mut impl ImageDecoder, policy: Policy) -> Result<(), PreviewError> {
    let (width, height) = decoder.dimensions();
    check_source(width, height, decoder.total_bytes(), policy)?;
    decoder.set_limits(limits(policy)).map_err(classify_decode)
}

fn classify_decode(error: image::ImageError) -> PreviewError {
    match error {
        image::ImageError::Limits(_) => PreviewError::Limit("decoder limits"),
        error => PreviewError::Decode(error.to_string()),
    }
}

/// Reduces a large source on several pixels at once: a 12-megapixel photo took longer to
/// reduce than to decode.
fn reduce(mut image: DynamicImage, side: u32) -> DynamicImage {
    use fast_image_resize::{FilterType, MulDiv, ResizeAlg, ResizeOptions, Resizer};
    // A grid thumbnail is small enough for the quicker filter.
    let (filter, fallback) = if side <= 128 {
        (FilterType::Bilinear, image::imageops::FilterType::Triangle)
    } else {
        (FilterType::Gaussian, image::imageops::FilterType::Gaussian)
    };
    let (width, height) = (image.width(), image.height());
    let ratio = f64::from(side) / f64::from(width.max(height));
    let fitted = |length: u32| ((f64::from(length) * ratio).round() as u32).max(1);
    let mut reduced = DynamicImage::new(fitted(width), fitted(height), image.color());
    // Colors weigh by their opacity. Done here in place: the resizer would copy the whole
    // source, which already takes up to half of the worker's memory.
    let alpha = MulDiv::new();
    let weighted = image.color().has_alpha() && alpha.multiply_alpha_inplace(&mut image).is_ok();
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(filter))
        .use_alpha(false);
    let mut reduced = match Resizer::new().resize(&image, &mut reduced, &options) {
        Ok(()) => reduced,
        Err(error) => {
            log::debug!("Image reduced without SIMD: {error}");
            image.resize(side, side, fallback)
        }
    };
    if weighted {
        let _ = alpha.divide_alpha_inplace(&mut reduced);
    }
    reduced
}

fn fitted(image: DynamicImage, policy: Policy) -> DynamicImage {
    if image.width() > policy.output_side || image.height() > policy.output_side {
        reduce(image, policy.output_side)
    } else {
        image
    }
}

fn fitted_bgra(image: DynamicImage, policy: Policy) -> RgbaImage {
    let image = fitted(image, policy);
    // Move an existing RGBA buffer instead of cloning every preview/frame.
    let mut image = image.into_rgba8();
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image
}

fn static_image(
    mut decoder: impl ImageDecoder,
    policy: Policy,
) -> Result<Vec<Frame>, PreviewError> {
    prepare_decoder(&mut decoder, policy)?;
    let orientation = decoder.orientation().map_err(classify_decode)?;
    let image = DynamicImage::from_decoder(decoder).map_err(classify_decode)?;
    // Turned once small: most photos of a phone are, which took as long as decoding them.
    let mut image = fitted(image, policy);
    image.apply_orientation(orientation);
    Ok(vec![Frame::new(fitted_bgra(image, policy))])
}

fn collect_frames(
    mut input: impl Iterator<Item = image::ImageResult<Frame>>,
    policy: Policy,
) -> Result<(Vec<Frame>, bool), PreviewError> {
    let started = Instant::now();
    let mut frames: Vec<Frame> = Vec::new();
    let mut retained = 0usize;
    loop {
        if !frames.is_empty() && started.elapsed() >= policy.animation_time {
            frames.truncate(1);
            return Ok((frames, true));
        }
        let Some(frame) = input.next() else {
            break;
        };
        // A truncated animation still shows the frames read before the damage, as browsers do.
        let frame = match frame {
            Ok(frame) => frame,
            Err(error) if frames.is_empty() => return Err(classify_decode(error)),
            Err(error) => {
                log::debug!("Animation cut at frame {}: {error}", frames.len());
                break;
            }
        };
        if frames.len() >= policy.frame_count {
            frames.truncate(1);
            return Ok((frames, true));
        }
        let (width, height) = frame.buffer().dimensions();
        if width == 0
            || height == 0
            || width > policy.source_side
            || height > policy.source_side
            || byte_len(width, height)? > policy.source_bytes
        {
            return Err(PreviewError::Limit("animation frame dimensions"));
        }
        // Like browsers, a delay under 20 ms means "unspecified": 100 ms.
        let delay = match frame.delay().numer_denom_ms() {
            (numer, denom) if u64::from(numer) < 20 * u64::from(denom) => {
                image::Delay::from_numer_denom_ms(100, 1)
            }
            _ => frame.delay(),
        };
        let buffer = fitted_bgra(DynamicImage::ImageRgba8(frame.into_buffer()), policy);
        let Some(total) = retained
            .checked_add(buffer.as_raw().len())
            .filter(|total| *total <= policy.frame_bytes)
        else {
            if frames.is_empty() {
                return Err(PreviewError::Limit("retained animation bytes"));
            }
            frames.truncate(1);
            return Ok((frames, true));
        };
        retained = total;
        frames.push(Frame::from_parts(buffer, 0, 0, delay));
    }
    if frames.is_empty() {
        return Err(PreviewError::Decode(
            "Image contains no decodable frame".into(),
        ));
    }
    Ok((frames, false))
}

mod heif;
pub mod ico_mask;

fn raster(
    data: &[u8],
    format: ImageFormat,
    policy: Policy,
) -> Result<(Vec<Frame>, bool), PreviewError> {
    match format {
        ImageFormat::Gif => {
            let mut decoder =
                image::codecs::gif::GifDecoder::new(Cursor::new(data)).map_err(classify_decode)?;
            prepare_decoder(&mut decoder, policy)?;
            collect_frames(decoder.into_frames(), policy)
        }
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(data))
                .map_err(classify_decode)?;
            prepare_decoder(&mut decoder, policy)?;
            if decoder.has_animation() {
                decoder
                    .set_background_color(image::Rgba([0, 0, 0, 0]))
                    .map_err(classify_decode)?;
                collect_frames(decoder.into_frames(), policy)
            } else {
                Ok((static_image(decoder, policy)?, false))
            }
        }
        ImageFormat::Ico => {
            let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
            reader.limits(limits(policy));
            let mut decoder = reader.into_decoder().map_err(classify_decode)?;
            prepare_decoder(&mut decoder, policy)?;
            let image = DynamicImage::from_decoder(decoder).map_err(classify_decode)?;
            let image = ico_mask::apply_legacy_mask(data, image);
            Ok((vec![Frame::new(fitted_bgra(image, policy))], false))
        }
        format => {
            let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
            reader.limits(limits(policy));
            let decoder = reader.into_decoder().map_err(classify_decode)?;
            Ok((static_image(decoder, policy)?, false))
        }
    }
}

/// Decodes SVG documents, which the raster decoders do not handle.
pub type SvgDecoder<'a> = dyn Fn(&[u8], Policy) -> Result<Vec<Frame>, PreviewError> + 'a;

pub fn decode(
    data: &[u8],
    policy: Policy,
    svg: &SvgDecoder<'_>,
) -> Result<DecodedImage, PreviewError> {
    let (frames, limited, natural_size) = match image::guess_format(data) {
        Ok(format) => {
            let (frames, limited) = raster(data, format, policy)?;
            (frames, limited, None)
        }
        Err(_) if heif::is_heif(data) => {
            let image = heif::decode(data, policy)?;
            (vec![Frame::new(fitted_bgra(image, policy))], false, None)
        }
        Err(_) => {
            // The renderer has already bounded SVGZ expansion before this second parse.
            let frames = svg(data, policy)?;
            (frames, false, svg_natural_size(data))
        }
    };
    Ok(DecodedImage {
        frames,
        limited,
        natural_size,
    })
}

#[cfg(test)]
#[path = "image_preview_decode/tests/buffers.rs"]
mod buffer_tests;
