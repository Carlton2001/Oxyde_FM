//! The shape of a picture or a video as displayed, from the few bytes that tell it: what the
//! gallery lays its cards out with before their thumbnails are made.
//!
//! Read in the interface's process, unlike everything that decodes: a worker for each file of
//! a folder would take as long as its thumbnails. Hence no codec, no buffer sized by the file,
//! at most `MAX_STEPS` places visited and `MAX_BODY` bytes held. A wrong answer only gives a
//! card a wrong shape, until its thumbnail, made in a worker, gives the right one.
use std::io::{Read, Seek, SeekFrom};

pub mod cover;

const MAX_STEPS: usize = 256;
const MAX_BODY: u64 = 64 * 1024;

/// Width and height in pixels, turned as the file asks. None for another format, or a
/// header that is damaged or too far.
pub fn read(input: &mut (impl Read + Seek)) -> Option<(u32, u32)> {
    let head = bytes(input, 0, 32)?;
    let size = match head.as_slice() {
        [0xff, 0xd8, ..] => jpeg(input)?,
        [0x89, b'P', b'N', b'G', ..] if head.get(12..16)? == b"IHDR" => {
            (big(head.get(16..20)?), big(head.get(20..24)?))
        }
        [b'G', b'I', b'F', b'8', ..] => (little(head.get(6..8)?), little(head.get(8..10)?)),
        [b'B', b'M', ..] => bitmap(&head)?,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => webp(&head)?,
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => boxed(input)?,
        _ => return None,
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

fn bytes(input: &mut (impl Read + Seek), start: u64, length: u64) -> Option<Vec<u8>> {
    let mut found = Vec::new();
    input.seek(SeekFrom::Start(start)).ok()?;
    input
        .take(length.min(MAX_BODY))
        .read_to_end(&mut found)
        .ok()?;
    Some(found)
}

/// Four bytes at most.
fn big(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0, |total, byte| total << 8 | u32::from(*byte))
}

fn little(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .rev()
        .fold(0, |total, byte| total << 8 | u32::from(*byte))
}

fn turned((width, height): (u32, u32), quarter: bool) -> (u32, u32) {
    if quarter {
        (height, width)
    } else {
        (width, height)
    }
}

/// Goes from segment to segment up to the frame, past the EXIF that says how to turn it.
fn jpeg(input: &mut (impl Read + Seek)) -> Option<(u32, u32)> {
    let mut at = 2;
    let mut quarter = false;
    for _ in 0..MAX_STEPS {
        let head = bytes(input, at, 9)?;
        if *head.first()? != 0xff {
            return None;
        }
        match *head.get(1)? {
            // Fill before a mark.
            0xff => at += 1,
            0x01 | 0xd0..=0xd7 => at += 2,
            // The pixels, or the end: no frame came before.
            0xd9 | 0xda => return None,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let size = (big(head.get(7..9)?), big(head.get(5..7)?));
                return Some(turned(size, quarter));
            }
            mark => {
                let length = u64::from(big(head.get(2..4)?));
                if length < 2 {
                    return None;
                }
                if mark == 0xe1 && !quarter {
                    let body = bytes(input, at + 4, length - 2)?;
                    quarter = body
                        .strip_prefix(b"Exif\0\0")
                        .is_some_and(|exif| quarter_turn(exif).unwrap_or(false));
                }
                at += 2 + length;
            }
        }
    }
    None
}

/// Whether the orientation of an EXIF block lays the picture on its side.
fn quarter_turn(exif: &[u8]) -> Option<bool> {
    let read = match exif.get(..2)? {
        b"II" => little,
        b"MM" => big,
        _ => return None,
    };
    let start = read(exif.get(4..8)?) as usize;
    let directory = exif.get(start..)?;
    let count = read(directory.get(..2)?) as usize;
    let entry = directory
        .get(2..)?
        .as_chunks::<12>()
        .0
        .iter()
        .take(count)
        .find(|entry| read(&entry[..2]) == 0x0112)?;
    Some((5..=8).contains(&read(&entry[8..10])))
}

fn bitmap(head: &[u8]) -> Option<(u32, u32)> {
    if little(head.get(14..18)?) == 12 {
        return Some((little(head.get(18..20)?), little(head.get(20..22)?)));
    }
    // A height below zero says that the first line comes first.
    let side = |from: usize| Some((little(head.get(from..from + 4)?) as i32).unsigned_abs());
    Some((side(18)?, side(22)?))
}

fn webp(head: &[u8]) -> Option<(u32, u32)> {
    match head.get(12..16)? {
        b"VP8 " => Some((
            little(head.get(26..28)?) & 0x3fff,
            little(head.get(28..30)?) & 0x3fff,
        )),
        b"VP8L" => {
            let bits = little(head.get(21..25)?);
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8X" => Some((little(head.get(24..27)?) + 1, little(head.get(27..30)?) + 1)),
        _ => None,
    }
}

/// A box's name with the place of its content.
type Found = ([u8; 4], u64, u64);

/// The boxes between two places of an HEIC, MP4 or QuickTime file.
fn boxes(input: &mut (impl Read + Seek), mut start: u64, end: u64) -> Vec<Found> {
    let mut found = Vec::new();
    while start < end && found.len() < MAX_STEPS {
        let Some(head) = bytes(input, start, 16).filter(|head| head.len() >= 8) else {
            break;
        };
        let (size, content) = match big(&head[..4]) {
            0 => (end - start, 8),
            1 if head.len() == 16 => (
                u64::from(big(&head[8..12])) << 32 | u64::from(big(&head[12..])),
                16,
            ),
            size => (u64::from(size), 8),
        };
        let Some(next) = start
            .checked_add(size)
            .filter(|next| size >= content && *next <= end)
        else {
            break;
        };
        found.push(([head[4], head[5], head[6], head[7]], start + content, next));
        start = next;
    }
    found
}

fn boxed(input: &mut (impl Read + Seek)) -> Option<(u32, u32)> {
    let length = input.seek(SeekFrom::End(0)).ok()?;
    let root = boxes(input, 0, length);
    let place = |all: &[Found], name: &[u8; 4]| {
        all.iter()
            .find(|(found, ..)| found == name)
            .map(|(_, start, end)| (*start, *end))
    };
    if let Some((start, end)) = place(&root, b"moov") {
        let tracks = boxes(input, start, end);
        return tracks
            .iter()
            .filter(|(name, ..)| name == b"trak")
            .find_map(|(_, start, end)| {
                let track = boxes(input, *start, *end);
                let (start, end) = place(&track, b"tkhd")?;
                video_track(&bytes(input, start, end - start)?)
            });
    }
    // A photo is cut in tiles, and keeps a thumbnail: its own size is the largest told.
    let (start, end) = place(&root, b"meta")?;
    let meta = boxes(input, start + 4, end);
    let (start, end) = place(&meta, b"iprp")?;
    let properties = boxes(input, start, end);
    let (start, end) = place(&properties, b"ipco")?;
    let mut largest = (0, 0);
    let mut quarter = false;
    for (name, start, end) in boxes(input, start, end) {
        let body = match &name {
            b"ispe" | b"irot" => bytes(input, start, end - start)?,
            _ => continue,
        };
        if &name == b"irot" {
            quarter |= body.first()? & 1 == 1;
        } else {
            let size = (big(body.get(4..8)?), big(body.get(8..12)?));
            let area = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
            if area(size) > area(largest) {
                largest = size;
            }
        }
    }
    Some(turned(largest, quarter))
}

/// The size in the header of a track; none for one of sound.
fn video_track(header: &[u8]) -> Option<(u32, u32)> {
    let matrix = if *header.first()? == 1 { 52 } else { 40 };
    let value = |at: usize| Some(big(header.get(matrix + at..matrix + at + 4)?));
    let size = (value(36)? >> 16, value(40)? >> 16);
    // The matrix of a video held upright turns it by a quarter.
    let quarter = value(0)? == 0 && value(4)? != 0;
    (size.0 > 0 && size.1 > 0).then_some(turned(size, quarter))
}

#[cfg(test)]
#[path = "picture_size/tests/formats.rs"]
mod tests;
