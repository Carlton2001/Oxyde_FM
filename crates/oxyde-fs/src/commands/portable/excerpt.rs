//! The parts of a large file its thumbnail is made from: the tags of a song, the first
//! seconds of a video. They keep their place in a copy whose length is that of the file and
//! which holds nothing elsewhere, so that the decoders read it as the file.
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};

/// What is wanted of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wanted {
    Cover,
    Frame,
}

const MIB: u64 = 1 << 20;
/// Files read whole, sooner than looked into.
const SMALL: u64 = 4 * MIB;
/// Read of a format whose parts are not known: its tags, or its first images.
const START: u64 = 8 * MIB;
/// Where some formats keep their tags or their index.
const END: u64 = 2 * MIB;
/// The most read in one go, a second and a half for a Pixel 7.
const MOST: u64 = 48 * MIB;
/// What follows the tags tells the decoder what the file is.
const FOLLOWING: u64 = 64 * 1024;
/// Seconds of video read: the grid shows the image at two, and decoders look ahead.
const SECONDS: u64 = 3;
/// Beyond, the file is not what it seems.
const MOST_BLOCKS: usize = 128;

/// Reads the given length from the given offset, fewer bytes at the end of the file only.
pub(super) type ReadAt<'a> = &'a mut dyn FnMut(u64, u64) -> io::Result<Vec<u8>>;

struct Excerpt<'a> {
    size: u64,
    read: ReadAt<'a>,
    copy: &'a mut File,
}

/// Copies what is `wanted` of a file of `size` bytes.
pub(super) fn copy(wanted: Wanted, size: u64, read: ReadAt, copy: &mut File) -> io::Result<()> {
    let mut excerpt = Excerpt { size, read, copy };
    if size <= SMALL {
        return excerpt.take(0, size).map(drop);
    }
    excerpt.copy.set_len(size)?;
    let start = excerpt.take(0, 16)?;
    match (wanted, start.get(4..8)) {
        (_, Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")) => {
            excerpt.film(wanted)
        }
        (Wanted::Cover, _) if start.starts_with(b"fLaC") => excerpt.flac(),
        (Wanted::Cover, _) if start.starts_with(b"ID3") => excerpt.id3(&start),
        _ => {
            excerpt.take(0, START)?;
            excerpt.take(size.saturating_sub(END).max(START), END)?;
            Ok(())
        }
    }
}

impl Excerpt<'_> {
    fn take(&mut self, offset: u64, length: u64) -> io::Result<Vec<u8>> {
        let length = length.min(self.size.saturating_sub(offset));
        if length > MOST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        if length == 0 {
            return Ok(Vec::new());
        }
        let bytes = (self.read)(offset, length)?;
        self.copy.seek(SeekFrom::Start(offset))?;
        self.copy.write_all(&bytes)?;
        Ok(bytes)
    }

    /// The pictures are among the blocks that precede the sound.
    fn flac(&mut self) -> io::Result<()> {
        let mut end = 4;
        for _ in 0..MOST_BLOCKS {
            let header = self.take(end, 4)?;
            let (Some(kind), Some(length)) = (header.first(), number(&header, 1, 3)) else {
                break;
            };
            end += 4 + length;
            if kind & 0x80 != 0 {
                break;
            }
        }
        self.take(0, end + FOLLOWING).map(drop)
    }

    fn id3(&mut self, start: &[u8]) -> io::Result<()> {
        // Seven bits a byte.
        let length = start.get(6..10).unwrap_or_default();
        let length = length
            .iter()
            .fold(0, |sum, byte| sum << 7 | u64::from(byte & 0x7F));
        self.take(0, 10 + length + FOLLOWING).map(drop)
    }

    /// MP4, MOV and M4A: all but the sound and the images, `mdat`, then what is needed of it.
    fn film(&mut self, wanted: Wanted) -> io::Result<()> {
        let (mut offset, mut data, mut needed) = (0, None, None);
        for _ in 0..MOST_BLOCKS {
            let header = self.take(offset, 16)?;
            let (Some(length), Some(kind)) = (number(&header, 0, 4), header.get(4..8)) else {
                break;
            };
            let length = match length {
                0 => self.size - offset,
                1 => number(&header, 8, 8).unwrap_or_default(),
                length => length,
            };
            if length < 8 {
                break;
            }
            match kind {
                b"mdat" => data = data.or(Some(offset)),
                b"moov" => needed = first_seconds(&self.take(offset, length)?),
                b"free" | b"skip" => {}
                _ if length <= MIB => drop(self.take(offset, length)?),
                _ => {}
            }
            offset = offset.saturating_add(length);
            if offset >= self.size {
                break;
            }
        }
        match (wanted, data) {
            (Wanted::Frame, Some(data)) => {
                // Without a table, the images are told piece by piece among the data.
                let end = needed.unwrap_or(data + START);
                self.take(data, end.saturating_sub(data)).map(drop)
            }
            _ => Ok(()),
        }
    }
}

/// The unsigned number of `length` bytes at `offset`.
fn number(bytes: &[u8], offset: usize, length: usize) -> Option<u64> {
    let bytes = bytes.get(offset..offset.checked_add(length)?)?;
    Some(
        bytes
            .iter()
            .fold(0, |sum, byte| sum << 8 | u64::from(*byte)),
    )
}

/// The content of the boxes of a kind among those `bytes` is made of.
fn boxes<'a>(mut bytes: &'a [u8], kind: &'a [u8; 4]) -> impl Iterator<Item = &'a [u8]> {
    std::iter::from_fn(move || loop {
        let length = number(bytes, 0, 4)? as usize;
        let content = bytes.get(8..length)?;
        let found = bytes[4..8] == *kind;
        bytes = &bytes[length..];
        if found {
            return Some(content);
        }
    })
}

/// Where the first seconds of the video end in the file, from its table: `u64::MAX` when
/// they are all of it.
fn first_seconds(moov: &[u8]) -> Option<u64> {
    let inside = moov.get(8..)?;
    boxes(inside, b"trak").find_map(|track| {
        let media = boxes(track, b"mdia").next()?;
        let handler = boxes(media, b"hdlr").next()?;
        if handler.get(8..12)? != b"vide" {
            return None;
        }
        let header = boxes(media, b"mdhd").next()?;
        let scale = number(header, if header.first()? == &1 { 20 } else { 12 }, 4)?;
        let information = boxes(media, b"minf").next()?;
        let table = boxes(information, b"stbl").next()?;
        let sample = sample_at(boxes(table, b"stts").next()?, scale * SECONDS)?;
        let chunk = chunk_of(boxes(table, b"stsc").next()?, sample)?;
        // The images end where a later chunk starts.
        let (offsets, width) = match boxes(table, b"stco").next() {
            Some(offsets) => (offsets, 4),
            None => (boxes(table, b"co64").next()?, 8),
        };
        let count = number(offsets, 4, 4)?;
        if count == 0 {
            return None;
        }
        if chunk + 1 >= count {
            return Some(u64::MAX);
        }
        number(offsets, 8 + (chunk as usize + 1) * width, width)
    })
}

/// How many images come before `time`, from the durations of runs of them.
fn sample_at(durations: &[u8], mut time: u64) -> Option<u64> {
    let mut samples = 0;
    for run in 0..number(durations, 4, 4)? as usize {
        let count = number(durations, 8 + run * 8, 4)?;
        let duration = number(durations, 12 + run * 8, 4)?;
        if duration > 0 && time / duration < count {
            return Some(samples + time / duration);
        }
        samples += count;
        time = time.saturating_sub(count * duration);
    }
    Some(samples)
}

/// The chunk holding the image `sample`, from the sizes of runs of chunks. Both from zero.
fn chunk_of(chunks: &[u8], mut sample: u64) -> Option<u64> {
    let runs = number(chunks, 4, 4)? as usize;
    for run in 0..runs {
        let first = number(chunks, 8 + run * 12, 4)?.checked_sub(1)?;
        let size = number(chunks, 12 + run * 12, 4)?.max(1);
        let next = match run + 1 < runs {
            true => number(chunks, 20 + run * 12, 4)?.checked_sub(1)?,
            false => u64::MAX,
        };
        let held = next.saturating_sub(first).saturating_mul(size);
        if sample < held {
            return Some(first + sample / size);
        }
        sample -= held;
    }
    None
}

#[cfg(test)]
#[path = "tests/excerpt.rs"]
mod tests;
