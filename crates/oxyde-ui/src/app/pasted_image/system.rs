//! The image Windows' clipboard holds, always written as PNG: applications offer it as
//! such, or as a raw bitmap.
use super::{png_end, refusal, NewItem, Offered, IMAGE_LIMIT};
use crate::i18n::Message;
use crate::platform::{ClipboardPicture, FileClipboard};
use image::{
    codecs::{
        bmp::BmpDecoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
    DynamicImage, ImageDecoder,
};
use std::io::{Cursor, Error, ErrorKind};

/// The image `clipboard` holds, `refused` where none can be written. An error is the
/// message telling why nothing was pasted. Blocking.
pub(in crate::app) fn read(
    clipboard: &dyn FileClipboard,
    refused: bool,
) -> Result<Offered, Message> {
    if refused {
        return if clipboard.has_image_format() {
            Err(Message::PasteImageRefused)
        } else {
            Ok(Offered::Nothing)
        };
    }
    let bytes = match clipboard.image(IMAGE_LIMIT).map_err(refusal)? {
        Some(ClipboardPicture::Png(mut bytes)) => {
            // The system may give more than its owner wrote.
            let end = png_end(&bytes).ok_or(Message::PasteImageUnreadable)?;
            bytes.truncate(end);
            bytes
        }
        Some(ClipboardPicture::Bitmap(dib)) => png(dib).map_err(refusal)?,
        None => return Ok(Offered::Nothing),
    };
    Ok(Offered::Image(NewItem::Image {
        bytes: bytes.into(),
        extension: "png",
    }))
}

/// A PNG file of a device-independent bitmap.
fn png(mut dib: Vec<u8>) -> std::io::Result<Vec<u8>> {
    repeat_masks(&mut dib);
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(&dib)).map_err(Error::other)?;
    // What the header announces may be far beyond the data.
    if decoder.total_bytes() > IMAGE_LIMIT as u64 {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut image = DynamicImage::from_decoder(decoder).map_err(Error::other)?;
    drop(dib);
    if let DynamicImage::ImageRgba8(pixels) = &image {
        // Many applications announce an alpha channel and leave it at zero.
        let all = |alpha| pixels.pixels().all(|pixel| pixel[3] == alpha);
        if all(0) || all(255) {
            image = image.into_rgb8().into();
        }
    }
    let mut file = Vec::new();
    image
        .write_with_encoder(PngEncoder::new_with_quality(
            &mut file,
            CompressionType::Fast,
            FilterType::Adaptive,
        ))
        .map_err(Error::other)?;
    Ok(file)
}

/// The latest headers hold the color masks. Some applications write them once more after
/// the header, as the decoder expects, and others do not.
fn repeat_masks(dib: &mut Vec<u8>) {
    const BITFIELDS: u32 = 3;
    let number = |at: usize| {
        dib.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let (Some(header @ (108 | 124)), Some(BITFIELDS)) = (number(0), number(16)) else {
        return;
    };
    let header = header as usize;
    let Some(masks) = dib.get(40..52).map(<[u8]>::to_vec) else {
        return;
    };
    if dib.len() > header && dib.get(header..header + masks.len()) != Some(&masks[..]) {
        dib.splice(header..header, masks);
    }
}

#[cfg(test)]
#[path = "tests/system.rs"]
mod tests;
