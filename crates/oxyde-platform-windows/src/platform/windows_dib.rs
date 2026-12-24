//! Device-independent bitmaps (`CF_DIB`) for applications that read no PNG from the
//! clipboard. They ignore transparency or misread it: the picture goes on white.
use crate::models::CommandError;
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};

const HEADER: usize = std::mem::size_of::<BITMAPINFOHEADER>();

fn too_large() -> CommandError {
    CommandError::SystemError("The image is too large for the clipboard".into())
}

/// A 24-bit bitmap, bottom row first, from straight BGRA pixels.
pub(super) fn opaque(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, CommandError> {
    let (columns, rows) = (width as usize, height as usize);
    let source_row = columns.checked_mul(4).ok_or_else(too_large)?;
    if source_row == 0 || rows == 0 || source_row.checked_mul(rows) != Some(bgra.len()) {
        return Err(CommandError::SystemError("Invalid image pixels".into()));
    }
    // Rows are aligned to four bytes.
    let stride = (columns * 3).next_multiple_of(4);
    let size = stride
        .checked_mul(rows)
        .filter(|size| u32::try_from(size + HEADER).is_ok())
        .ok_or_else(too_large)?;
    let header = BITMAPINFOHEADER {
        biSize: HEADER as u32,
        biWidth: i32::try_from(width).map_err(|_| too_large())?,
        biHeight: i32::try_from(height).map_err(|_| too_large())?,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB.0,
        biSizeImage: size as u32,
        ..Default::default()
    };
    let mut dib = Vec::new();
    dib.try_reserve_exact(HEADER + size)
        .map_err(|error| CommandError::SystemError(error.to_string()))?;
    dib.resize(HEADER, 0);
    unsafe {
        dib.as_mut_ptr()
            .cast::<BITMAPINFOHEADER>()
            .write_unaligned(header);
    }
    for row in bgra.chunks_exact(source_row).rev() {
        for pixel in row.as_chunks::<4>().0 {
            let [blue, green, red, alpha] = *pixel;
            dib.extend_from_slice(&[blue, green, red].map(|channel| on_white(channel, alpha)));
        }
        dib.resize(dib.len() + stride - columns * 3, 0);
    }
    Ok(dib)
}

fn on_white(channel: u8, alpha: u8) -> u8 {
    if alpha == 255 {
        return channel;
    }
    let (channel, alpha) = (u32::from(channel), u32::from(alpha));
    ((channel * alpha + 255 * (255 - alpha) + 127) / 255) as u8
}

#[cfg(test)]
#[path = "windows_dib/tests/dib.rs"]
mod tests;
