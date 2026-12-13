//! A PDF page's text and character boxes between a Viewer worker and the parent,
//! poppler's on Linux and PDFium's on Windows. Boxes travel as 16-bit fractions of
//! the page, finer than a pixel of the Viewer's pages.
use super::PdfPageText;
use crate::models::CommandError;

/// Characters sent for one page; a denser page keeps its beginning.
pub(super) const MAX_CHARS: usize = 1 << 20;
/// Flag of a Viewer request for a page's text rather than its pixels.
pub(super) const TEXT_REQUEST: u32 = 1 << 31;
const TEXT: u8 = 0;
const ERROR: u8 = 1;
const SCALE: f32 = u16::MAX as f32;

pub(super) fn encode(page: Result<PdfPageText, CommandError>) -> Vec<u8> {
    let page = match page {
        Ok(page) => page,
        Err(error) => {
            let detail = match error {
                CommandError::Other(detail) => detail,
                error => error.to_string(),
            };
            let mut bytes = vec![ERROR];
            bytes.extend_from_slice(detail.as_bytes());
            return bytes;
        }
    };
    let count = page.boxes.len().min(MAX_CHARS);
    let end = page
        .text
        .char_indices()
        .nth(count)
        .map_or(page.text.len(), |(index, _)| index);
    let text = &page.text[..end];
    let count = count.min(text.chars().count());
    let mut bytes = Vec::with_capacity(9 + text.len() + count * 8);
    bytes.push(TEXT);
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
    bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
    for side in page.boxes[..count].iter().flatten() {
        let side = (side.clamp(0.0, 1.0) * SCALE).round() as u16;
        bytes.extend_from_slice(&side.to_le_bytes());
    }
    bytes
}

pub(super) fn decode(bytes: &[u8]) -> Result<PdfPageText, CommandError> {
    let invalid = || CommandError::Other("Invalid PDF text reply".into());
    let (&kind, rest) = bytes.split_first().ok_or_else(invalid)?;
    if kind == ERROR {
        return Err(CommandError::Other(
            String::from_utf8_lossy(rest).into_owned(),
        ));
    }
    if kind != TEXT || rest.len() < 8 {
        return Err(invalid());
    }
    let word = |at: usize| u32::from_le_bytes(rest[at..at + 4].try_into().unwrap()) as usize;
    let (count, length) = (word(0), word(4));
    if count > MAX_CHARS || rest.len() != 8 + length + count * 8 {
        return Err(invalid());
    }
    let text = std::str::from_utf8(&rest[8..8 + length]).map_err(|_| invalid())?;
    if text.chars().count() != count {
        return Err(invalid());
    }
    let boxes = rest[8 + length..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|side| {
            let at = |index: usize| {
                f32::from(u16::from_le_bytes([side[index], side[index + 1]])) / SCALE
            };
            [at(0), at(2), at(4), at(6)]
        })
        .collect();
    Ok(PdfPageText {
        text: text.to_owned(),
        boxes,
    })
}

#[cfg(test)]
#[path = "pdf_text/tests/codec.rs"]
mod tests;
