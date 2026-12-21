//! Cache generation and publication. The caller owns the concrete pixel buffers.
use crate::models::CommandError;
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub trait CacheCodec<I> {
    fn read(&self, path: &Path) -> Result<I, CommandError>;
    fn transparent(&self, image: &I) -> bool;
    fn write(&self, path: &Path, temp: &Path, image: &I) -> Result<(), CommandError>;
}
static CACHE_TEMP_ID: AtomicU64 = AtomicU64::new(0);
/// The cache's purge generation. Writing holds it shared; a purge holds it alone, so it
/// waits for a thumbnail being written, and one generated before it is not written after.
#[derive(Default)]
pub struct ThumbnailCache(std::sync::RwLock<u64>);
pub static CACHE: ThumbnailCache = ThumbnailCache(std::sync::RwLock::new(0));

/// Held while the generated caches are removed (on Windows the icon writer has its own).
impl ThumbnailCache {
    pub fn pause(&self) -> impl Drop + '_ {
        let mut generation = self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *generation = generation.wrapping_add(1);
        generation
    }
}

/// Where a thumbnail with transparency is cached: JPEG has no alpha channel, so it
/// goes to a PNG beside the opaque JPEG entry instead.
fn transparent_cache_file(cache_file: &Path) -> std::path::PathBuf {
    cache_file.with_extension("png")
}

pub fn cached_thumbnail<I>(
    codec: &impl CacheCodec<I>,
    path: String,
    kind: &str,
    generate: impl FnOnce(String) -> Result<I, CommandError>,
) -> Result<I, CommandError> {
    let source = &crate::utils::path_text::decode(&path);
    let metadata =
        fs::metadata(source).map_err(|error| CommandError::IoError(error.to_string()))?;
    // Without a modification date the key could not tell an edited file apart.
    let Some(modified_ns) = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
    else {
        return generate(path);
    };
    let Some(cache_root) = crate::app_paths::cache_dir() else {
        log::warn!("Cannot resolve the user cache directory; thumbnail will not be cached");
        return generate(path);
    };
    let cache_dir = cache_root.join("thumbnails");
    // Windows names are case-insensitive: `C:\A.png` and `c:\a.png` share an entry.
    #[cfg(target_os = "windows")]
    let key_path = path.to_lowercase();
    #[cfg(not(target_os = "windows"))]
    let key_path = path.as_str();
    let key =
        blake3::hash(format!("v2|{kind}|{key_path}|{}|{modified_ns}", metadata.len()).as_bytes())
            .to_hex();
    let cache_file = cache_dir.join(format!("{key}.jpg"));

    CACHE.entry(codec, &cache_file, || {
        generate(path.clone()).map_err(|error| {
            log::warn!("Could not generate {kind} thumbnail for {path}: {error}");
            error
        })
    })
}

impl ThumbnailCache {
    pub fn entry<I>(
        &self,
        codec: &impl CacheCodec<I>,
        cache_file: &Path,
        generate: impl FnOnce() -> Result<I, CommandError>,
    ) -> Result<I, CommandError> {
        let transparent_file = transparent_cache_file(cache_file);
        if let Ok(image) = codec
            .read(cache_file)
            .or_else(|_| codec.read(&transparent_file))
        {
            return Ok(image);
        }
        let generation = *self
            .0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Persistence is optional. Keep a generated image usable even when its cache
        // directory cannot be created, encoded, synchronized or published.
        let image = generate()?;
        let gate = self
            .0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *gate != generation {
            return Ok(image);
        }
        let cache_file = if codec.transparent(&image) {
            transparent_file.as_path()
        } else {
            cache_file
        };
        let write_result = (|| -> Result<(), CommandError> {
            let cache_dir = cache_file.parent().ok_or_else(|| {
                CommandError::Other("Thumbnail cache has no parent directory".to_string())
            })?;
            let temp_id = CACHE_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let name = cache_file.file_stem().unwrap_or_default().to_string_lossy();
            let temp_file =
                cache_dir.join(format!("{name}.{}.{}.tmp", std::process::id(), temp_id));
            codec.write(cache_file, &temp_file, &image)
        })();
        if let Err(error) = write_result {
            log::warn!(
                "Could not cache thumbnail at {}: {error}",
                cache_file.display()
            );
        }
        Ok(image)
    }
}
