//! What Paste takes from the clipboard when the file clipboard gave nothing: the image it
//! holds, written as a file as Nautilus does (a screenshot, "Copy image" in a browser or
//! in Oxyde). On Linux, first the files another application offers.
use super::new_item::NewItem;
use crate::i18n::Message;
use std::io::ErrorKind;

#[cfg(not(target_os = "windows"))]
mod offer;
#[cfg(not(target_os = "windows"))]
pub(super) use offer::{offers_image, read, text};
#[cfg(target_os = "windows")]
mod system;
#[cfg(target_os = "windows")]
pub(super) use system::read;

/// Far above a screenshot: the image is held in memory while it is read.
const IMAGE_LIMIT: usize = 256 * 1024 * 1024;

/// What the clipboard gives Paste when the file clipboard gave no file.
pub(super) enum Offered {
    /// Files another application offers, which win over an image, and whether they are
    /// cut (Linux).
    #[cfg(not(target_os = "windows"))]
    Files(Vec<String>, bool),
    Image(NewItem),
    Nothing,
}

/// Why the clipboard could not be read, as the notice tells it.
fn refusal(error: std::io::Error) -> Message {
    log::warn!("The clipboard could not be read: {error}");
    match error.kind() {
        ErrorKind::TimedOut => Message::PasteNoAnswer,
        ErrorKind::FileTooLarge => Message::PasteImageTooLarge,
        _ => Message::PasteImageUnreadable,
    }
}

/// Where the PNG file `bytes` hold ends, None when it is none or was cut off.
fn png_end(bytes: &[u8]) -> Option<usize> {
    const LAST_CHUNK: &[u8] = b"IEND\xae\x42\x60\x82";
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    // A few writers leave something after the last chunk.
    let tail = bytes.len().saturating_sub(1024);
    bytes[tail..]
        .windows(LAST_CHUNK.len())
        .rposition(|end| end == LAST_CHUNK)
        .map(|at| tail + at + LAST_CHUNK.len())
}
