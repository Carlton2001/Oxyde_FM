//! What Paste takes on Linux from the clipboard's types when the file clipboard gave
//! nothing: files another application offers, else the image it holds, written as a file
//! as Nautilus does (a screenshot, "Copy image" in a browser or in Oxyde). The bytes are
//! written as they are offered, checked by their signature: nothing is decoded here.
use super::new_item::NewItem;
use crate::i18n::Message;
use crate::platform::FileClipboard;
use gpui::ClipboardSource;
use std::io::ErrorKind;

/// The formats written, the preferred one first, with their extension.
const FORMATS: [(&str, &str); 7] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
    ("image/gif", "gif"),
    ("image/avif", "avif"),
    ("image/tiff", "tiff"),
    ("image/bmp", "bmp"),
];
/// Far above a screenshot: the image is held in memory while it is read.
const IMAGE_LIMIT: usize = 256 * 1024 * 1024;
/// The paths of tens of thousands of files.
const TEXT_LIMIT: usize = 16 * 1024 * 1024;

/// What the clipboard gives Paste when the file clipboard gave no file.
pub(super) enum Offered {
    /// Files another application offers, which win over an image, and whether they are
    /// cut.
    Files(Vec<String>, bool),
    Image(NewItem),
    Nothing,
}

/// The clipboard's text. Blocking. An owner that does not answer is not asked twice
/// here: `read` tells it.
pub(super) fn text(source: &dyn ClipboardSource) -> Option<String> {
    let types = source.types().ok()?;
    if !types.iter().any(|mime_type| mime_type == "UTF8_STRING") {
        return None;
    }
    let bytes = source.read("UTF8_STRING", TEXT_LIMIT).ok()?;
    String::from_utf8(bytes).ok()
}

/// Whether an image Paste can write is among `types`.
pub(super) fn offers_image(types: &[String]) -> bool {
    FORMATS
        .iter()
        .any(|(mime_type, _)| types.iter().any(|offered| offered == mime_type))
}

/// Reads what `source` offers: files, else an image unless `image` is None (Paste as
/// link). `image` is whether none can be written where it is pasted. An error is the
/// message telling why nothing was pasted. Blocking.
pub(super) fn read(
    source: &dyn ClipboardSource,
    clipboard: &dyn FileClipboard,
    image: Option<bool>,
) -> Result<Offered, Message> {
    let types = source.types().map_err(refusal)?;
    // Oxyde's own files are its file clipboard's to give.
    let mut silent = false;
    if !source.owned() {
        let failed = std::cell::Cell::new(None);
        let read = |mime_type: &str| {
            source
                .read(mime_type, TEXT_LIMIT)
                .map_err(|error| failed.set(Some(error.kind())))
                .ok()
        };
        if let Some((paths, cut)) = clipboard.files_offered(&types, &read) {
            return Ok(Offered::Files(paths, cut));
        }
        silent = failed.get() == Some(ErrorKind::TimedOut);
    }
    let format = FORMATS
        .into_iter()
        .find(|(mime_type, _)| types.iter().any(|offered| offered == mime_type));
    let (Some(refused), Some((mime_type, extension))) = (image, format) else {
        return if silent {
            Err(Message::PasteNoAnswer)
        } else {
            Ok(Offered::Nothing)
        };
    };
    if refused {
        return Err(Message::PasteImageRefused);
    }
    let bytes = source.read(mime_type, IMAGE_LIMIT).map_err(refusal)?;
    if !recognized(extension, &bytes) {
        return Err(Message::PasteImageUnreadable);
    }
    Ok(Offered::Image(NewItem::Image {
        bytes: bytes.into(),
        extension,
    }))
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

/// Whether `bytes` begin as their format does and, where the format tells its own end,
/// are whole: an owner that dies midway closes its pipe as one that finished.
fn recognized(extension: &str, bytes: &[u8]) -> bool {
    let number = |at: usize| {
        bytes
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
    };
    match extension {
        "png" => {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                // The last chunk, and what a few writers leave after it.
                && bytes[bytes.len().saturating_sub(1024)..]
                    .windows(8)
                    .any(|end| end == b"IEND\xae\x42\x60\x82")
        }
        "jpg" => bytes.starts_with(b"\xff\xd8\xff"),
        "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "webp" => {
            bytes.starts_with(b"RIFF")
                && bytes.get(8..12) == Some(b"WEBP")
                && number(4).is_some_and(|length| length as usize + 8 <= bytes.len())
        }
        "avif" => matches!(bytes.get(4..12), Some(b"ftypavif" | b"ftypavis")),
        "tiff" => bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*"),
        "bmp" => bytes.starts_with(b"BM") && bytes.len() > 26,
        _ => false,
    }
}

#[cfg(test)]
#[path = "pasted_image/tests.rs"]
mod tests;
