//! Size, duration and date from the headers of video files. Nothing is decoded, and
//! damaged lengths only stop the reading.
use super::{date, FileMetadata};
use std::io::{self, Read, Seek, SeekFrom};

const MAX_BOXES: usize = 4096;
const MAX_BODY: u64 = 1024 * 1024;

/// A box's name with the place of its content.
type Found = ([u8; 4], u64, u64);

fn big(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |total, byte| total << 8 | u64::from(*byte))
}

fn bytes<R: Read + Seek>(input: &mut R, start: u64, end: u64) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    input.seek(SeekFrom::Start(start))?;
    input
        .take((end - start).min(MAX_BODY))
        .read_to_end(&mut content)?;
    Ok(content)
}

/// The boxes between two places of an MP4 or QuickTime file.
fn boxes<R: Read + Seek>(input: &mut R, mut start: u64, end: u64) -> Vec<Found> {
    let mut found = Vec::new();
    while start + 8 <= end && found.len() < MAX_BOXES {
        let Ok(head) = bytes(input, start, (start + 16).min(end)) else {
            break;
        };
        let Some(name) = head.get(4..8).and_then(|name| name.try_into().ok()) else {
            break;
        };
        let (size, content) = match big(&head[..4]) {
            0 => (end - start, 8),
            1 if head.len() == 16 => (big(&head[8..]), 16),
            size => (size, 8),
        };
        let Some(next) = start
            .checked_add(size)
            .filter(|next| size >= content && *next <= end)
        else {
            break;
        };
        found.push((name, start + content, next));
        start = next;
    }
    found
}

fn inside<R: Read + Seek>(input: &mut R, all: &[Found], name: &[u8; 4]) -> Vec<Found> {
    all.iter()
        .find(|(found, ..)| found == name)
        .map(|(_, start, end)| boxes(input, *start, *end))
        .unwrap_or_default()
}

pub(super) fn mp4<R: Read + Seek>(data: &mut FileMetadata, input: &mut R, length: u64) -> bool {
    let root = boxes(input, 0, length);
    let movie = inside(input, &root, b"moov");
    if movie.is_empty() {
        return false;
    }
    for (name, start, end) in &movie {
        match name {
            b"mvhd" => {
                let body = bytes(input, *start, *end).unwrap_or_default();
                let wide = body.first() == Some(&1);
                let (created, scale, duration) = if wide {
                    (4..12, 20..24, 24..32)
                } else {
                    (4..8, 12..16, 16..20)
                };
                let value = |range| body.get(range).map(big).unwrap_or_default();
                let scale = value(scale);
                if scale > 0 {
                    data.add_duration(value(duration) as f64 / scale as f64);
                }
                // Counted from 1904; cameras without a clock leave zero.
                let created = value(created) as i64 - 2_082_844_800;
                if let Some(time) = chrono::DateTime::from_timestamp(created, 0) {
                    if created > 0 {
                        let time = time.format("%Y-%m-%d %H:%M:%S").to_string();
                        data.add("taken_utc", &time);
                    }
                }
            }
            b"trak" => {
                let track = boxes(input, *start, *end);
                let Some((_, start, end)) = track.iter().find(|(name, ..)| name == b"tkhd") else {
                    continue;
                };
                let body = bytes(input, *start, *end).unwrap_or_default();
                let at = if body.first() == Some(&1) { 52 } else { 40 };
                let side = |from: usize| body.get(from..from + 4).map(big).unwrap_or_default();
                let (width, height) = (side(at + 36) >> 16, side(at + 40) >> 16);
                // The matrix of a video held upright turns it by a quarter.
                let turned = side(at) == 0 && side(at + 4) != 0;
                let (width, height) = if turned {
                    (height, width)
                } else {
                    (width, height)
                };
                data.add_size(width as u32, height as u32);
            }
            // Apple's own tags hold the local time of the recording.
            b"meta" => {
                let content = boxes(input, *start, *end);
                let mut dates = None;
                if let Some((_, start, end)) = content.iter().find(|(name, ..)| name == b"keys") {
                    let body = bytes(input, *start, *end).unwrap_or_default();
                    dates = key_index(&body, b"com.apple.quicktime.creationdate");
                }
                let Some(index) = dates else { continue };
                for (name, start, end) in inside(input, &content, b"ilst") {
                    if big(&name) != index {
                        continue;
                    }
                    let body = bytes(input, start, end).unwrap_or_default();
                    let text = body.get(16..).map(String::from_utf8_lossy);
                    if let Some(taken) = text.and_then(|text| date(&text)) {
                        data.add("taken", &taken);
                    }
                }
            }
            _ => {}
        }
    }
    true
}

/// The place of a name, counted from one, in the list of a `keys` box.
fn key_index(body: &[u8], wanted: &[u8]) -> Option<u64> {
    let mut rest = body.get(8..)?;
    let mut index = 1;
    while rest.len() >= 8 {
        let size = big(&rest[..4]) as usize;
        let entry = rest.get(8..size)?;
        if entry == wanted {
            return Some(index);
        }
        rest = &rest[size..];
        index += 1;
    }
    None
}

/// The EXIF directories (`CMT1`, `CMT2`) of a Canon CR3.
pub(super) fn canon_directories<R: Read + Seek>(input: &mut R, length: u64) -> Vec<Vec<u8>> {
    let root = boxes(input, 0, length);
    let mut found = Vec::new();
    for (name, start, end) in inside(input, &root, b"moov") {
        if &name != b"uuid" || end - start < 16 {
            continue;
        }
        for (name, start, end) in boxes(input, start + 16, end) {
            if matches!(&name, b"CMT1" | b"CMT2") {
                found.extend(bytes(input, start, end));
            }
        }
    }
    found
}

pub(super) fn avi<R: Read + Seek>(data: &mut FileMetadata, input: &mut R) -> bool {
    let Ok(head) = bytes(input, 0, 88) else {
        return false;
    };
    // The main header always comes first: RIFF, the header list, then `avih`.
    if head.get(24..28) != Some(b"avih") {
        return false;
    }
    let value = |at: usize| {
        let bytes = head.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    };
    let field = |index: usize| value(32 + index * 4).unwrap_or_default();
    data.add_duration(f64::from(field(0)) * f64::from(field(4)) / 1e6);
    data.add_size(field(8), field(9));
    true
}

const SEGMENT: u64 = 0x1853_8067;
const CLUSTER: u64 = 0x1f43_b675;
const INFO: u64 = 0x1549_a966;
const TRACKS: u64 = 0x1654_ae6b;
const TRACK: u64 = 0xae;
const VIDEO: u64 = 0xe0;

/// A number of variable length; its mark is kept in names and dropped in sizes.
fn varint(bytes: &[u8], keep: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let length = first.leading_zeros() as usize + 1;
    let all = bytes.get(..length).filter(|_| length <= 8)?;
    let value = big(all);
    let mark = 1u64 << (7 * length);
    Some((if keep { value } else { value & (mark - 1) }, length))
}

pub(super) fn matroska<R: Read + Seek>(
    data: &mut FileMetadata,
    input: &mut R,
    length: u64,
) -> bool {
    let mut open = vec![(0, length)];
    let mut known = false;
    let mut scale = 1_000_000.;
    let mut duration = None;
    let mut size = (0, 0);
    let mut budget = MAX_BOXES;
    while let Some((mut start, end)) = open.pop() {
        while start < end && budget > 0 {
            budget -= 1;
            let Ok(head) = bytes(input, start, (start + 12).min(end)) else {
                return known;
            };
            let Some((id, first)) = varint(&head, true) else {
                break;
            };
            let Some((count, second)) = varint(&head[first..], false) else {
                break;
            };
            let content = start + (first + second) as u64;
            // A live recording leaves the size unknown, all bits set.
            let unknown = count == (1u64 << (7 * second)) - 1;
            let next = if unknown {
                end
            } else {
                content.saturating_add(count).min(end)
            };
            if id == CLUSTER {
                budget = 0;
                break;
            }
            if matches!(id, SEGMENT | INFO | TRACKS | TRACK | VIDEO) {
                known |= id == SEGMENT;
                open.push((next, end));
                open.push((content, next));
                break;
            }
            if next - content <= 4096 {
                let body = match id {
                    0x2a_d7b1 | 0x4489 | 0x4461 | 0x7ba9 | 0xb0 | 0xba => {
                        bytes(input, content, next).unwrap_or_default()
                    }
                    _ => Vec::new(),
                };
                match id {
                    0x2a_d7b1 => scale = big(&body) as f64,
                    0x4489 => {
                        duration = match body.len() {
                            4 => Some(f64::from(f32::from_bits(big(&body) as u32))),
                            8 => Some(f64::from_bits(big(&body))),
                            _ => None,
                        }
                    }
                    0x4461 if body.len() == 8 => {
                        // Nanoseconds from 2001.
                        let seconds = (big(&body) as i64).div_euclid(1_000_000_000);
                        let time = chrono::DateTime::from_timestamp(seconds + 978_307_200, 0);
                        if let Some(time) = time {
                            let time = time.format("%Y-%m-%d %H:%M:%S").to_string();
                            data.add("taken_utc", &time);
                        }
                    }
                    0x7ba9 => data.add("title", &String::from_utf8_lossy(&body)),
                    0xb0 if size.0 == 0 => size.0 = big(&body) as u32,
                    0xba if size.1 == 0 => size.1 = big(&body) as u32,
                    _ => {}
                }
            }
            start = next;
        }
        if budget == 0 {
            break;
        }
    }
    if let Some(duration) = duration {
        data.add_duration(duration * scale / 1e9);
    }
    data.add_size(size.0, size.1);
    known
}
