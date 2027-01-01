//! Whether a song holds a cover and its shape, from its tags: where each says that its
//! picture lies, then the header of that picture. Bounded as the parent module is.
use super::{big, boxes, bytes, little, MAX_BODY, MAX_STEPS};
use std::io::{Read, Seek, SeekFrom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Sized(u32, u32),
    Missing,
}

/// A picture of a song: whether it is its front cover, and its place.
type Picture = (bool, u64, u64);

/// None where the tags do not tell: damaged, or written in a way only the worker reads.
pub fn read(input: &mut (impl Read + Seek)) -> Option<Cover> {
    let head = bytes(input, 0, 12)?;
    let pictures = match head.as_slice() {
        [b'I', b'D', b'3', ..] => {
            let pictures = id3(input, 0)?;
            // Some taggers put this tag in front of a FLAC, which keeps its own pictures.
            let after = after_id3(&head)?;
            if pictures.is_empty() && bytes(input, after, 4)? == b"fLaC" {
                flac(input, after)?
            } else {
                pictures
            }
        }
        [b'f', b'L', b'a', b'C', ..] => flac(input, 0)?,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => chunks(input, little)?,
        [b'F', b'O', b'R', b'M', _, _, _, _, b'A', b'I', b'F', _] => chunks(input, big)?,
        [b'O', b'g', b'g', b'S', ..] => ogg(input)?,
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => mp4(input),
        // An MP3 that starts with its sound: tags put at its end hold no cover, or seldom.
        [0xff, mark, ..] if mark & 0xe0 == 0xe0 => Vec::new(),
        _ => return None,
    };
    let front = pictures.iter().find(|(front, ..)| *front);
    let Some((_, start, end)) = front.or(pictures.first()).copied() else {
        return Some(Cover::Missing);
    };
    let (width, height) = super::read(&mut Part {
        input,
        start,
        end,
        at: start,
    })?;
    Some(Cover::Sized(width, height))
}

/// Seven bits to a byte.
fn synchsafe(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |total, byte| total << 7 | u64::from(byte & 0x7f))
}

/// Where a file goes on after the ID3 tag that starts it, whose footer is not in its size.
fn after_id3(head: &[u8]) -> Option<u64> {
    let footer = if head.get(5)? & 0x10 != 0 { 10 } else { 0 };
    Some(10 + synchsafe(head.get(6..10)?) + footer)
}

fn id3(input: &mut (impl Read + Seek), start: u64) -> Option<Vec<Picture>> {
    let head = bytes(input, start, 10)?;
    let version = *head.get(3)?;
    // Rewritten bytes, a compressed tag or an extended header.
    if !(2..=4).contains(&version) || head.get(5)? & 0xc0 != 0 {
        return None;
    }
    let mut at = start + 10;
    let end = at + synchsafe(head.get(6..10)?);
    let (name, length) = if version == 2 { (3, 6) } else { (4, 10) };
    let mut pictures = Vec::new();
    for _ in 0..MAX_STEPS {
        if at + length >= end {
            return Some(pictures);
        }
        let frame = bytes(input, at, length)?;
        if *frame.first()? == 0 {
            return Some(pictures);
        }
        let size = match version {
            2 => u64::from(big(frame.get(3..6)?)),
            3 => u64::from(big(frame.get(4..8)?)),
            _ => synchsafe(frame.get(4..8)?),
        };
        let body = at + length;
        at = body + size;
        if at > end {
            return None;
        }
        if matches!(frame.get(..name)?, b"PIC" | b"APIC") {
            if version > 2 && *frame.get(9)? != 0 {
                return None;
            }
            pictures.push(id3_picture(input, body, at, version)?);
        }
    }
    None
}

fn id3_picture(
    input: &mut (impl Read + Seek),
    start: u64,
    end: u64,
    version: u8,
) -> Option<Picture> {
    let head = bytes(input, start, (end - start).min(1024))?;
    let wide = matches!(head.first()?, 1 | 2);
    // After the encoding, a format of three letters or a MIME type and its zero.
    let kind = if version == 2 {
        4
    } else {
        2 + head.get(1..)?.iter().position(|byte| *byte == 0)?
    };
    let front = *head.get(kind)? == 3;
    let text = head.get(kind + 1..)?;
    let description = if wide {
        2 * text.as_chunks().0.iter().position(|pair| *pair == [0, 0])? + 2
    } else {
        text.iter().position(|byte| *byte == 0)? + 1
    };
    Some((front, start + (kind + 1 + description) as u64, end))
}

/// From the `fLaC` at `start`.
fn flac(input: &mut (impl Read + Seek), start: u64) -> Option<Vec<Picture>> {
    let mut at = start + 4;
    let mut pictures = Vec::new();
    for _ in 0..MAX_STEPS {
        let head = bytes(input, at, 4)?;
        let body = at + 4;
        at = body + u64::from(big(head.get(1..4)?));
        if head.first()? & 0x7f == 6 {
            let front = big(&bytes(input, body, 4)?) == 3;
            // Its MIME type and its description, then sizes that taggers often leave at zero.
            let mut place = body + 4;
            for _ in 0..2 {
                place += 4 + u64::from(big(&bytes(input, place, 4)?));
            }
            pictures.push((front, place + 20, at));
        }
        if head.first()? & 0x80 != 0 {
            return Some(pictures);
        }
    }
    None
}

/// The ID3 tag among the chunks of a WAV or AIFF file.
fn chunks(input: &mut (impl Read + Seek), number: fn(&[u8]) -> u32) -> Option<Vec<Picture>> {
    let mut at = 12;
    for _ in 0..MAX_STEPS {
        let head = bytes(input, at, 8)?;
        let Some(size) = head.get(4..8) else {
            return Some(Vec::new());
        };
        if head[..4].eq_ignore_ascii_case(b"id3 ") {
            return id3(input, at + 8);
        }
        let size = u64::from(number(size));
        at += 8 + size + size % 2;
    }
    None
}

/// A cover is there as text cut in pages: its shape is left to the worker.
fn ogg(input: &mut (impl Read + Seek)) -> Option<Vec<Picture>> {
    let start = bytes(input, 0, MAX_BODY)?;
    let holds = |name: &[u8]| {
        start
            .windows(name.len())
            .any(|part| part.eq_ignore_ascii_case(name))
    };
    (!holds(b"METADATA_BLOCK_PICTURE=") && !holds(b"COVERART=")).then(Vec::new)
}

fn mp4(input: &mut (impl Read + Seek)) -> Vec<Picture> {
    let mut find = || {
        let (mut start, mut end) = (0, input.seek(SeekFrom::End(0)).ok()?);
        // Each box with what precedes the boxes, or the picture, that it holds.
        for (name, before) in [
            (b"moov", 0),
            (b"udta", 0),
            (b"meta", 4),
            (b"ilst", 0),
            (b"covr", 0),
            (b"data", 8),
        ] {
            let all = boxes(input, start, end);
            let found = all.iter().find(|(found, ..)| found == name)?;
            (start, end) = (found.1 + before, found.2);
        }
        Some((true, start, end))
    };
    find().into_iter().collect()
}

/// The picture alone, read as a file of its own.
struct Part<'a, R> {
    input: &'a mut R,
    start: u64,
    end: u64,
    at: u64,
}

impl<R: Read + Seek> Read for Part<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self.end.saturating_sub(self.at);
        let wanted = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        self.input.seek(SeekFrom::Start(self.at))?;
        let read = self.input.read(&mut buffer[..wanted])?;
        self.at += read as u64;
        Ok(read)
    }
}

impl<R> Seek for Part<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => self.start.checked_add(place),
            SeekFrom::End(distance) => self.end.checked_add_signed(distance),
            SeekFrom::Current(distance) => self.at.checked_add_signed(distance),
        };
        self.at = place
            .filter(|place| *place >= self.start)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.at - self.start)
    }
}

#[cfg(test)]
#[path = "tests/cover.rs"]
mod tests;
