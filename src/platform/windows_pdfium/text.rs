//! PDFium's characters made into the text and boxes the Viewer selects, as poppler's
//! are on Linux: one box per character, a line break between lines.
use super::super::PdfPageText;

/// One of PDFium's characters: a UTF-16 unit, and its box as fractions of the page.
pub(super) struct Char {
    pub code: u32,
    /// Added by PDFium between words and lines; its box is not meaningful.
    pub generated: bool,
    pub bounds: Option<[f32; 4]>,
}

pub(super) fn assemble(chars: Vec<Char>) -> PdfPageText {
    let mut text = String::new();
    let mut boxes: Vec<Option<[f32; 4]>> = Vec::new();
    let mut chars = chars.into_iter().peekable();
    while let Some(first) = chars.next() {
        let mut bounds = first.bounds.filter(|_| !first.generated);
        let c = match first.code {
            high @ 0xD800..=0xDBFF => {
                match chars.next_if(|next| (0xDC00..=0xDFFF).contains(&next.code)) {
                    Some(low) => {
                        bounds = union(bounds, low.bounds.filter(|_| !low.generated));
                        char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low.code - 0xDC00))
                            .unwrap_or(char::REPLACEMENT_CHARACTER)
                    }
                    None => char::REPLACEMENT_CHARACTER,
                }
            }
            // PDFium ends lines with \r\n: the \n alone remains, as poppler's.
            0x0D if chars.peek().is_some_and(|next| next.code == 0x0A) => continue,
            0x0D => '\n',
            // PDFium's mark for a hyphen drawn at the end of a line.
            0x02 => '-',
            0x09 | 0x0A => char::from_u32(first.code).unwrap(),
            code if code < 0x20 => continue,
            code => char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER),
        };
        text.push(c);
        boxes.push(bounds.filter(|side| side[2] > side[0] || side[3] > side[1]));
    }
    PdfPageText {
        text,
        boxes: fill_missing(boxes),
    }
}

fn union(a: Option<[f32; 4]>, b: Option<[f32; 4]>) -> Option<[f32; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

/// A character without a box gets an empty one where the previous ends, or the next
/// starts, so that it widens no line's bounds.
fn fill_missing(boxes: Vec<Option<[f32; 4]>>) -> Vec<[f32; 4]> {
    let mut next = None;
    let mut following: Vec<Option<[f32; 4]>> = boxes
        .iter()
        .rev()
        .map(|side| {
            if side.is_some() {
                next = *side;
            }
            next
        })
        .collect();
    following.reverse();
    let mut previous: Option<[f32; 4]> = None;
    boxes
        .into_iter()
        .zip(following)
        .map(|(side, following)| match side {
            Some(side) => {
                previous = Some(side);
                side
            }
            None => match (previous, following) {
                (Some(p), _) => [p[2], p[1], p[2], p[3]],
                (None, Some(n)) => [n[0], n[1], n[0], n[3]],
                (None, None) => [0.0; 4],
            },
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/text.rs"]
mod tests;
