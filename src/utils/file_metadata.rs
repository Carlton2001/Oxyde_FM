//! Descriptive fields of photos, music, videos and documents, for batch renaming.
//! Reads untrusted files: called only in an isolated worker. The format comes from the
//! content, and the reply is a short list of names and bounded texts.
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
};

mod document;
mod photo;
mod video;
mod xmp;

const MAX_TAGS: usize = 64;
const MAX_VALUE: usize = 512;
/// What a parser may hold of a file it cannot read by parts.
const MAX_SOURCE: u64 = 64 * 1024 * 1024;

/// Names are those of the batch rename fields (`commands::batch_rename::Field`), plus
/// `taken_utc` for the videos that keep no local time.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileMetadata {
    /// The content has a format this reader knows; it may still hold no tag.
    pub known: bool,
    pub tags: Vec<(String, String)>,
}

impl FileMetadata {
    pub fn validate(&self) -> io::Result<()> {
        let valid = self.tags.len() <= MAX_TAGS
            && self
                .tags
                .iter()
                .all(|(name, value)| name.len() <= 32 && value.chars().count() <= MAX_VALUE);
        valid
            .then_some(())
            .ok_or_else(|| io::Error::other("Invalid file metadata reply"))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let tag = self.tags.iter().find(|(key, _)| key == name);
        tag.map(|(_, value)| value.as_str())
    }

    /// Keeps the first value of each name, on one line and without control characters.
    fn add(&mut self, name: &str, value: &str) {
        if self.tags.len() >= MAX_TAGS || self.get(name).is_some() {
            return;
        }
        let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = text
            .chars()
            .filter(|character| !character.is_control())
            .take(MAX_VALUE)
            .collect();
        if !text.is_empty() {
            self.tags.push((name.to_owned(), text));
        }
    }

    fn add_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || self.get("width").is_some() {
            return;
        }
        self.add("width", &width.to_string());
        self.add("height", &height.to_string());
        self.add("dimensions", &format!("{width}x{height}"));
        self.add(
            "orientation",
            match width.cmp(&height) {
                std::cmp::Ordering::Greater => "Landscape",
                std::cmp::Ordering::Less => "Portrait",
                std::cmp::Ordering::Equal => "Square",
            },
        );
        let pixels = f64::from(width) * f64::from(height) / 1e6;
        self.add("megapixels", &decimal(pixels));
    }

    fn add_duration(&mut self, seconds: f64) {
        if seconds.is_finite() && (0.5..1e8).contains(&seconds) {
            self.add("duration", &format!("{}", seconds.round() as u64));
        }
    }
}

/// One decimal at most, none when it is zero.
fn decimal(value: f64) -> String {
    let rounded = (value * 10.).round() / 10.;
    format!("{rounded}")
}

/// `2025-08-14T18:32:04.12+02:00` or `2025:08:14 18:32:04` as `2025-08-14 18:32:04`, the
/// time left out when the source gives none. The zone is dropped: it is the clock's time.
fn date(text: &str) -> Option<String> {
    let text = text.trim();
    let day = text.get(..10)?.replace(':', "-");
    let day = chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d").ok()?;
    let time = text
        .get(11..19)
        .and_then(|time| chrono::NaiveTime::parse_from_str(time, "%H:%M:%S").ok())
        .or_else(|| {
            let time = text.get(11..16)?;
            chrono::NaiveTime::parse_from_str(time, "%H:%M").ok()
        });
    Some(match time {
        Some(time) => format!("{day} {time}"),
        None => day.to_string(),
    })
}

pub fn read(file: File) -> io::Result<FileMetadata> {
    let mut data = FileMetadata::default();
    let length = file.metadata()?.len();
    let mut input = BufReader::new(file);
    let mut head = Vec::new();
    input.by_ref().take(64).read_to_end(&mut head)?;
    input.rewind()?;
    match sniff(&head) {
        Kind::Xmp => {
            let mut packet = Vec::new();
            input
                .take(xmp::MAX_PACKET as u64 + 1)
                .read_to_end(&mut packet)?;
            data.known = xmp::read(&mut data, &packet);
        }
        Kind::Audio => audio(&mut data, input.into_inner())?,
        Kind::Media => {
            data.known = video::mp4(&mut data, &mut input, length);
            // Titles and artists live in the same tags as those of music files.
            input.rewind()?;
            let _ = audio(&mut data, input.into_inner());
        }
        Kind::Raw3 => data.known = photo::cr3(&mut data, &mut input, length),
        Kind::Matroska => data.known = video::matroska(&mut data, &mut input, length),
        Kind::Avi => data.known = video::avi(&mut data, &mut input),
        Kind::Zip => data.known = document::zipped(&mut data, input),
        Kind::Pdf => data.known = document::pdf(&mut data, &mut input)?,
        Kind::Raf => {
            let mut place = [0; 8];
            input.seek(SeekFrom::Start(84))?;
            input.read_exact(&mut place)?;
            let [a, b, c, d, e, f, g, h] = place;
            let start = u32::from_be_bytes([a, b, c, d]);
            let size = u64::from(u32::from_be_bytes([e, f, g, h])).min(MAX_SOURCE);
            input.seek(SeekFrom::Start(start.into()))?;
            let mut preview = Vec::new();
            input.take(size).read_to_end(&mut preview)?;
            photo::read(&mut data, &mut io::Cursor::new(preview), true)?;
        }
        Kind::Image => photo::read(&mut data, &mut input, false)?,
    }
    data.validate()?;
    Ok(data)
}

fn audio(data: &mut FileMetadata, file: File) -> io::Result<()> {
    let (tags, duration) = super::audio_metadata::read_text(file)?;
    data.known = true;
    for (key, value) in tags {
        let name = match key.as_str() {
            "TrackTitle" => "title",
            "TrackArtist" => "artist",
            "AlbumArtist" => "album_artist",
            "AlbumTitle" => "album",
            "Genre" => "genre",
            "CopyrightMessage" => "copyright",
            "Year" | "RecordingDate" => {
                let year = value.trim().get(..4).filter(|year| {
                    year.bytes().all(|digit| digit.is_ascii_digit()) && *year != "0000"
                });
                if let Some(year) = year {
                    data.add("year", year);
                }
                continue;
            }
            "TrackNumber" | "DiscNumber" => {
                let (name, width) = if key == "TrackNumber" {
                    ("track", 2)
                } else {
                    ("disc", 1)
                };
                // `3/12` is track 3: the total is no part of the number.
                let number = value.split('/').next().unwrap_or_default().trim();
                match number.parse::<u32>() {
                    Ok(number) => data.add(name, &format!("{number:0width$}")),
                    Err(_) => data.add(name, number),
                }
                continue;
            }
            _ => continue,
        };
        data.add(name, &value);
    }
    data.add_duration(duration.as_secs_f64());
    Ok(())
}

enum Kind {
    Xmp,
    Audio,
    /// MP4 and QuickTime, music included.
    Media,
    Raw3,
    Matroska,
    Avi,
    Zip,
    Pdf,
    Raf,
    Image,
}

fn sniff(head: &[u8]) -> Kind {
    let text = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let first = text.iter().find(|byte| !byte.is_ascii_whitespace());
    let at = |start: usize, mark: &[u8]| head.get(start..start + mark.len()) == Some(mark);
    if first == Some(&b'<') {
        Kind::Xmp
    } else if at(0, b"%PDF") {
        Kind::Pdf
    } else if at(0, b"PK\x03\x04") {
        Kind::Zip
    } else if at(0, b"\x1a\x45\xdf\xa3") {
        Kind::Matroska
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        Kind::Avi
    } else if at(0, b"FUJIFILMCCD-RAW ") {
        Kind::Raf
    } else if at(4, b"ftyp") {
        match head.get(8..12) {
            Some(b"crx ") => Kind::Raw3,
            Some(
                b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1"
                | b"avif" | b"avis",
            ) => Kind::Image,
            _ => Kind::Media,
        }
    } else if [&b"moov"[..], b"mdat", b"wide", b"free", b"skip"]
        .iter()
        .any(|mark| at(4, mark))
    {
        Kind::Media
    } else if [
        &b"ID3"[..],
        b"fLaC",
        b"OggS",
        b"FORM",
        b"MAC ",
        b"wvPk",
        b"MPCK",
        b"MP+",
    ]
    .iter()
    .any(|mark| at(0, mark))
        || at(0, b"RIFF") && at(8, b"WAVE")
        || matches!(head, [0xff, second, ..] if second & 0xe0 == 0xe0)
    {
        Kind::Audio
    } else {
        Kind::Image
    }
}

#[cfg(test)]
#[path = "file_metadata/tests/formats.rs"]
mod tests;
