//! Audio tags and bounded cover pixels. Windows calls this only in the LPAC worker.
use lofty::{
    config::ParseOptions,
    file::{AudioFile, FileType, TaggedFileExt},
    picture::PictureType,
    probe::Probe,
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io};

pub const MAX_REPLY: usize = 8 * 1024 * 1024;
const MAX_TAGS: usize = 256;
const MAX_VALUE: usize = 4096;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const COVER_SIDE: u32 = 512;

#[derive(Default, Serialize, Deserialize)]
pub struct AudioMetadata {
    pub tags: Vec<(String, String)>,
    pub cover: Option<Cover>,
    /// Absent from replies of older workers.
    #[serde(default)]
    pub format: AudioFormat,
}

/// Technical description shown under the player; every field is optional.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct AudioFormat {
    pub codec: Option<String>,
    /// Kilobits per second.
    pub bitrate: Option<u32>,
    /// Hertz.
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Cover {
    pub width: u32,
    pub height: u32,
    /// BGRA pixels, already decoded by the worker; base64 in the worker's
    /// reply, where an array of numbers made a 1 MiB cover 3 to 4 MB of text.
    #[serde(with = "crate::utils::base64_bytes")]
    pub pixels: Vec<u8>,
}

impl AudioMetadata {
    pub fn validate(&self) -> io::Result<()> {
        let tags_ok = self.tags.len() <= MAX_TAGS
            && self
                .tags
                .iter()
                .map(|(key, value)| key.len() + value.len())
                .sum::<usize>()
                <= MAX_TEXT_BYTES
            && self.tags.iter().all(|(key, value)| {
                key.chars().count() <= MAX_VALUE && value.chars().count() <= MAX_VALUE
            });
        let cover_ok = self.cover.as_ref().is_none_or(|cover| {
            cover.width > 0
                && cover.height > 0
                && cover.width <= COVER_SIDE
                && cover.height <= COVER_SIDE
                && cover.pixels.len() == cover.width as usize * cover.height as usize * 4
        });
        let format_ok = self
            .format
            .codec
            .as_ref()
            .is_none_or(|codec| codec.len() <= 32);
        if tags_ok && cover_ok && format_ok {
            Ok(())
        } else {
            Err(io::Error::other("Invalid audio metadata reply"))
        }
    }
}

pub fn read(file: File) -> io::Result<AudioMetadata> {
    let tagged = Probe::new(file)
        .guess_file_type()?
        .options(ParseOptions::new().read_properties(true))
        .read()
        .map_err(io::Error::other)?;
    let mut metadata = AudioMetadata {
        format: format(&tagged),
        ..Default::default()
    };
    metadata.tags = texts(&tagged);
    metadata.cover = extract_cover(&tagged, COVER_SIDE, &mut None);
    metadata.validate()?;
    Ok(metadata)
}

/// Texts and duration alone: no cover is decoded.
pub fn read_text(file: File) -> io::Result<(Vec<(String, String)>, std::time::Duration)> {
    let tagged = Probe::new(file)
        .guess_file_type()?
        .options(ParseOptions::new().read_properties(true))
        .read()
        .map_err(io::Error::other)?;
    Ok((texts(&tagged), tagged.properties().duration()))
}

fn texts(tagged: &lofty::file::TaggedFile) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    // Prefer the primary tag; retain additional values from other tag formats.
    let tags = tagged
        .primary_tag()
        .into_iter()
        .chain(tagged.tags().iter().filter(|tag| {
            Some(tag.tag_type()) != tagged.primary_tag().map(|primary| primary.tag_type())
        }));
    let mut text_bytes = 0;
    for tag in tags {
        for item in tag.items() {
            let Some(value) = item.value().text().or_else(|| item.value().locator()) else {
                continue;
            };
            let key = format!("{:?}", item.key());
            let pair = (bounded(&key), bounded(value));
            let bytes = pair.0.len() + pair.1.len();
            if !pair.1.trim().is_empty()
                && !found.contains(&pair)
                && found.len() < MAX_TAGS
                && text_bytes + bytes <= MAX_TEXT_BYTES
            {
                text_bytes += bytes;
                found.push(pair);
            }
        }
    }
    const ORDER: &[&str] = &[
        "TrackTitle",
        "TrackArtist",
        "AlbumTitle",
        "AlbumArtist",
        "RecordingDate",
        "Year",
        "Genre",
        "TrackNumber",
        "TrackTotal",
        "DiscNumber",
        "DiscTotal",
    ];
    found.sort_by_key(|(key, _)| {
        ORDER
            .iter()
            .position(|item| *item == key)
            .unwrap_or(ORDER.len())
    });
    found
}

pub fn read_cover(file: File, thumbnail: bool) -> io::Result<Option<Cover>> {
    CoverReader::default().read(file, thumbnail)
}

/// A session keeps only its last decoded cover (at most 1 MiB), keyed by encoded content.
#[derive(Default)]
pub struct CoverReader {
    last: Option<(blake3::Hash, u32, Cover)>,
}

impl CoverReader {
    pub fn read(&mut self, file: File, thumbnail: bool) -> io::Result<Option<Cover>> {
        let tagged = Probe::new(file)
            .guess_file_type()?
            .options(ParseOptions::new().read_properties(false))
            .read()
            .map_err(io::Error::other)?;
        let cover = extract_cover(
            &tagged,
            if thumbnail { 128 } else { COVER_SIDE },
            &mut self.last,
        );
        if cover.is_none() && tagged.tags().iter().any(|tag| !tag.pictures().is_empty()) {
            return Err(io::Error::other(
                "Embedded audio cover could not be decoded within its limits",
            ));
        }
        Ok(cover)
    }
}

fn extract_cover(
    tagged: &lofty::file::TaggedFile,
    side: u32,
    cached: &mut Option<(blake3::Hash, u32, Cover)>,
) -> Option<Cover> {
    let pictures: Vec<_> = tagged
        .tags()
        .iter()
        .flat_map(|tag| tag.pictures())
        .collect();
    // Front cover first, then any decodable embedded picture. Never load external URLs.
    for picture in pictures
        .iter()
        .filter(|p| p.pic_type() == PictureType::CoverFront)
        .chain(
            pictures
                .iter()
                .filter(|p| p.pic_type() != PictureType::CoverFront),
        )
    {
        if picture.data().len() > 16 * 1024 * 1024 {
            continue;
        }
        let digest = blake3::hash(picture.data());
        if let Some((hash, cached_side, cover)) = cached {
            if *hash == digest && *cached_side == side {
                return Some(cover.clone());
            }
        }
        let policy = super::image_preview_decode::Policy {
            output_side: side,
            frame_count: 1,
            frame_bytes: 4 * 1024 * 1024,
            source_bytes: 64 * 1024 * 1024,
            ..super::image_preview_decode::POLICY
        };
        let decoded = super::image_preview_decode::decode(picture.data(), policy, &|_, _| {
            Err(super::image_preview_decode::PreviewError::Decode(
                "Unsupported cover format".into(),
            ))
        });
        if let Ok(decoded) = decoded {
            if let Some(frame) = decoded.frames.into_iter().next() {
                let pixels = frame.into_buffer();
                let cover = Cover {
                    width: pixels.width(),
                    height: pixels.height(),
                    pixels: pixels.into_raw(),
                };
                *cached = Some((digest, side, cover.clone()));
                return Some(cover);
            }
        }
    }
    None
}

fn format(tagged: &lofty::file::TaggedFile) -> AudioFormat {
    let codec = match tagged.file_type() {
        FileType::Aac => "AAC",
        FileType::Aiff => "AIFF",
        FileType::Ape => "APE",
        FileType::Flac => "FLAC",
        FileType::Mpeg => "MP3",
        FileType::Mp4 => "MP4",
        FileType::Mpc => "Musepack",
        FileType::Opus => "Opus",
        FileType::Vorbis => "Vorbis",
        FileType::Speex => "Speex",
        FileType::Wav => "WAV",
        FileType::WavPack => "WavPack",
        _ => "",
    };
    let properties = tagged.properties();
    AudioFormat {
        codec: (!codec.is_empty()).then(|| codec.to_owned()),
        bitrate: properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .filter(|rate| *rate > 0),
        sample_rate: properties.sample_rate().filter(|rate| *rate > 0),
        bit_depth: properties.bit_depth().filter(|depth| *depth > 0),
        channels: properties.channels().filter(|channels| *channels > 0),
    }
}

fn bounded(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(MAX_VALUE)
        .collect()
}

#[cfg(test)]
#[path = "audio_metadata/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "audio_metadata/tests/compatibility.rs"]
mod compatibility;
