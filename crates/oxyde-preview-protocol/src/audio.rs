use serde::{Deserialize, Serialize};
use std::io;

pub const MAX_REPLY: usize = 8 * 1024 * 1024;
pub const MAX_TAGS: usize = 256;
pub const MAX_VALUE: usize = 4096;
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
pub const COVER_SIDE: u32 = 512;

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
    #[serde(with = "oxyde_core::utils::base64_bytes")]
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

#[cfg(test)]
#[path = "audio/tests/validation.rs"]
mod tests;

#[cfg(test)]
#[path = "audio/tests/compatibility.rs"]
mod compatibility;
