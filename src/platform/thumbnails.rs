fn cached_thumbnail_in(
    path: &Path,
    generate: impl FnOnce() -> Result<RgbaImage, CommandError>,
) -> Result<RgbaImage, CommandError> {
    thumbnail_cache::CACHE.entry(&CacheCodec, path, generate)
}
use super::fixtures::cache::*;
use super::thumbnail_cache;
use crate::models::CommandError;
use image::RgbaImage;
use oxyde_preview_protocol::thumbnails::{
    ThumbnailDecodeLimits, CACHE_DECODE_LIMITS, SOURCE_DECODE_LIMITS, THUMB_SIZE,
};
use std::{fs, path::Path};
#[cfg(test)]
#[path = "../../crates/platform-native/thumbnails/tests/thumbnail_cache_write_tests.rs"]
mod thumbnail_cache_write_tests;
#[cfg(test)]
#[path = "../../crates/platform-native/thumbnails/tests/thumbnail_decode_security_tests.rs"]
mod thumbnail_decode_security_tests;
