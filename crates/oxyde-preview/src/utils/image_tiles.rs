//! Pieces of a decoded picture reduced by powers of two, for a viewer that paints a
//! large picture from tiles. Pixels are straight BGRA (or RGBA), four bytes each.
//!
//! A pixel of level `L` is the mean of the `2^L` by `2^L` block of source pixels it
//! stands for, of those the picture has at its edges. A box keeps every level on the
//! same grid, so a piece made alone equals the same piece of the whole level. Colors
//! weigh by their opacity, as in `image_preview_decode::reduce`.
use fast_image_resize::{
    images::{Image, ImageRef},
    FilterType, MulDiv, PixelType, ResizeAlg, ResizeOptions, Resizer,
};

/// Rows of the level premultiplied at once, which bounds the copy of a transparent source.
const STRIP: u32 = 64;

#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
    /// Lets the reduction skip the weighting by opacity, and the copy it needs.
    pub opaque: bool,
}

/// A piece in level pixels; it may reach past the level's edges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Region {
    pub left: i64,
    pub top: i64,
    pub width: u32,
    pub height: u32,
}

pub fn is_opaque(pixels: &[u8]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == 255)
}

/// The pixels of `region` at `level`. Outside the picture, its edges are repeated.
pub fn level_region(source: Source, level: u32, region: Region) -> Vec<u8> {
    let factor = 1u32 << level;
    let (columns, rows) = (
        source.width.div_ceil(factor),
        source.height.div_ceil(factor),
    );
    // The part that exists, then the same with the edges repeated around it.
    let within = |start: i64, length: u32, end: u32| {
        let first = start.clamp(0, i64::from(end) - 1) as u32;
        let last = (start + i64::from(length)).clamp(i64::from(first) + 1, i64::from(end)) as u32;
        (first, last - first)
    };
    let (left, width) = within(region.left, region.width, columns);
    let (top, height) = within(region.top, region.height, rows);
    let core = core_pixels(source, factor, left, top, width, height);
    if (i64::from(left), i64::from(top), width, height)
        == (region.left, region.top, region.width, region.height)
    {
        return core;
    }
    let mut pixels = Vec::with_capacity(region.width as usize * region.height as usize * 4);
    for y in 0..region.height {
        let y = (region.top + i64::from(y) - i64::from(top)).clamp(0, i64::from(height) - 1);
        let row = &core[y as usize * width as usize * 4..][..width as usize * 4];
        for x in 0..region.width {
            let x = (region.left + i64::from(x) - i64::from(left)).clamp(0, i64::from(width) - 1);
            pixels.extend_from_slice(&row[x as usize * 4..][..4]);
        }
    }
    pixels
}

/// A piece lying within the level.
fn core_pixels(
    source: Source,
    factor: u32,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let stride = width as usize * 4;
    let mut pixels = vec![0; stride * height as usize];
    // Columns and rows made of whole blocks; a partial one may follow them.
    let whole_width = width.min((source.width / factor).saturating_sub(left));
    let whole_height = height.min((source.height / factor).saturating_sub(top));
    let source_stride = source.width as usize * 4;
    if factor == 1 {
        for (row, output) in pixels.chunks_exact_mut(stride).enumerate() {
            let start = (top as usize + row) * source_stride + left as usize * 4;
            output.copy_from_slice(&source.pixels[start..start + stride]);
        }
        return pixels;
    }
    let mut done = (whole_width, whole_height);
    if whole_width > 0 && whole_height > 0 {
        let whole = Block {
            left: left * factor,
            top: top * factor,
            width: whole_width,
            height: whole_height,
        };
        if let Err(error) = reduce_blocks(source, factor, whole, &mut pixels, stride) {
            log::debug!("Image tile reduced without SIMD: {error}");
            done = (0, 0);
        }
    }
    for y in 0..height {
        for x in 0..width {
            if x < done.0 && y < done.1 {
                continue;
            }
            let pixel = mean(source, factor, left + x, top + y);
            pixels[y as usize * stride + x as usize * 4..][..4].copy_from_slice(&pixel);
        }
    }
    pixels
}

/// Whole blocks: the source's pixel where they start, their count in level pixels.
struct Block {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
}

fn reduce_blocks(
    source: Source,
    factor: u32,
    block: Block,
    output: &mut [u8],
    stride: usize,
) -> Result<(), String> {
    let error = |error: &dyn std::fmt::Display| error.to_string();
    let image = ImageRef::new(source.width, source.height, source.pixels, PixelType::U8x4)
        .map_err(|e| error(&e))?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Box))
        .use_alpha(false);
    let mut resizer = Resizer::new();
    let row_bytes = block.width as usize * 4;
    let strip = if source.opaque { block.height } else { STRIP };
    let source_width = block.width * factor;
    let mut first = 0;
    while first < block.height {
        let rows = strip.min(block.height - first);
        let mut reduced = Image::new(block.width, rows, PixelType::U8x4);
        let top = block.top + first * factor;
        if source.opaque {
            let options = options.crop(
                f64::from(block.left),
                f64::from(top),
                f64::from(source_width),
                f64::from(rows * factor),
            );
            resizer
                .resize(&image, &mut reduced, &options)
                .map_err(|e| error(&e))?;
        } else {
            let mut copy = Image::new(source_width, rows * factor, PixelType::U8x4);
            let bytes = source_width as usize * 4;
            for (row, line) in copy.buffer_mut().chunks_exact_mut(bytes).enumerate() {
                let start =
                    (top as usize + row) * source.width as usize * 4 + block.left as usize * 4;
                line.copy_from_slice(&source.pixels[start..start + bytes]);
            }
            let alpha = MulDiv::new();
            alpha
                .multiply_alpha_inplace(&mut copy)
                .map_err(|e| error(&e))?;
            resizer
                .resize(&copy, &mut reduced, &options)
                .map_err(|e| error(&e))?;
            alpha
                .divide_alpha_inplace(&mut reduced)
                .map_err(|e| error(&e))?;
        }
        for (row, line) in reduced.buffer().chunks_exact(row_bytes).enumerate() {
            output[(first as usize + row) * stride..][..row_bytes].copy_from_slice(line);
        }
        first += rows;
    }
    Ok(())
}

/// Level pixel `(x, y)`, from the source pixels its block has.
fn mean(source: Source, factor: u32, x: u32, y: u32) -> [u8; 4] {
    let (mut color, mut plain, mut alpha, mut count) = ([0u64; 3], [0u64; 3], 0u64, 0u64);
    for row in y * factor..((y + 1) * factor).min(source.height) {
        for column in x * factor..((x + 1) * factor).min(source.width) {
            let start = (row as usize * source.width as usize + column as usize) * 4;
            let pixel = &source.pixels[start..start + 4];
            let weight = u64::from(pixel[3]);
            for channel in 0..3 {
                color[channel] += u64::from(pixel[channel]) * weight;
                plain[channel] += u64::from(pixel[channel]);
            }
            alpha += weight;
            count += 1;
        }
    }
    let rounded = |sum: u64, by: u64| ((sum + by / 2) / by.max(1)) as u8;
    let mut pixel = [0; 4];
    for channel in 0..3 {
        pixel[channel] = if alpha > 0 {
            rounded(color[channel], alpha)
        } else {
            rounded(plain[channel], count)
        };
    }
    pixel[3] = rounded(alpha, count);
    pixel
}

#[cfg(test)]
#[path = "image_tiles/tests/reduction.rs"]
mod tests;
