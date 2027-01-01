//! The image another application, or Copy image, put on the clipboard, which Paste writes
//! as a file. Only when it comes alone: a spreadsheet or a word processor joins a picture
//! of what was copied to its text.
use super::{
    has_file_format, offers, registered_format, ClipboardReadSession, LockedClipboardData,
};
use crate::platform::{windows_system_paste, ClipboardPicture};
use std::io::{Error, ErrorKind, Result};
use windows::Win32::System::{
    DataExchange::{EnumClipboardFormats, GetClipboardData},
    Ole::{CF_DIB, CF_DIBV5, CF_UNICODETEXT},
};

/// The names a PNG file is offered under. It keeps the transparency bitmaps lose.
const PNG: [&std::ffi::CStr; 2] = [c"PNG", c"image/png"];

fn png_format() -> Option<u32> {
    PNG.into_iter()
        .filter_map(|name| registered_format(name).ok())
        .find(|format| offers(*format))
}

/// Without opening the clipboard, which would make the owner render what it only
/// promised. Windows offers any bitmap as `CF_DIB`, and any text as `CF_UNICODETEXT`.
pub(in crate::platform) fn available() -> bool {
    (offers(CF_DIB.0 as u32) || png_format().is_some())
        && !offers(CF_UNICODETEXT.0 as u32)
        && !has_file_format()
        && !windows_system_paste::available()
}

/// The bitmap its owner wrote, listed before the one Windows makes of it.
fn bitmap_format() -> Option<u32> {
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            return None;
        }
        if [CF_DIB, CF_DIBV5]
            .iter()
            .any(|dib| u32::from(dib.0) == format)
        {
            return Some(format);
        }
    }
}

/// The data of `format`, copied for the clipboard to be closed at once. The clipboard
/// must be open.
fn copy(format: u32, limit: usize) -> Result<Vec<u8>> {
    let handle = unsafe { GetClipboardData(format) }.map_err(Error::other)?;
    let data = unsafe { LockedClipboardData::new(handle) }
        .map_err(|error| Error::other(format!("{error:?}")))?;
    let data = data.bytes();
    if data.len() > limit {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(data.len())?;
    bytes.extend_from_slice(data);
    Ok(bytes)
}

pub(in crate::platform) fn read(limit: usize) -> Result<Option<ClipboardPicture>> {
    if !available() {
        return Ok(None);
    }
    let _session =
        ClipboardReadSession::wait().map_err(|error| Error::new(ErrorKind::TimedOut, error))?;
    // Another application may have copied something else meanwhile.
    if !available() {
        return Ok(None);
    }
    let png = png_format().map(|format| copy(format, limit));
    match (png, bitmap_format()) {
        (Some(Ok(png)), _) => Ok(Some(ClipboardPicture::Png(png))),
        // The owner did not give the PNG it promised, or one too large.
        (_, Some(format)) => copy(format, limit).map(|dib| Some(ClipboardPicture::Bitmap(dib))),
        (Some(Err(error)), None) => Err(error),
        (None, None) => Ok(None),
    }
}

#[cfg(test)]
#[path = "tests/picture.rs"]
mod tests;
