//! Worker-only cover cache: file revisions stay separate, identical pixels share storage.
use crate::preview_disk::Detail;
use gpui::RenderImage;
use image::RgbaImage;
use oxyde_platform_api::models::FileStamp;
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex, OnceLock, Weak},
};

/// Distinct covers the pool tracks at once.
const MAX_SHARED: usize = 4096;

#[derive(Default)]
struct Pool(HashMap<blake3::Hash, Weak<RenderImage>>);

impl Pool {
    fn share(&mut self, key: blake3::Hash, image: Arc<RenderImage>) -> Arc<RenderImage> {
        if let Some(shared) = self.0.get(&key).and_then(Weak::upgrade) {
            return shared;
        }
        // Dropped covers are swept only once the pool fills, not at each new one.
        if self.0.len() >= MAX_SHARED {
            self.0.retain(|_, image| image.strong_count() > 0);
        }
        // Every entry still shared: the new image goes unshared rather than one of
        // them, which a later identical cover would then copy.
        if self.0.len() < MAX_SHARED {
            self.0.insert(key, Arc::downgrade(&image));
        }
        image
    }
}

/// The pixels' identity, hashed before the pool is locked.
fn pixels_key(image: &RenderImage) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    let size = image.size(0);
    hash.update(&(size.width.0 as u32).to_le_bytes());
    hash.update(&(size.height.0 as u32).to_le_bytes());
    hash.update(image.as_bytes(0).unwrap_or_default());
    hash.finalize()
}

/// What a cover is kept for: a grid that shows it at this detail, or hovering.
type Usage = Option<Detail>;

/// As many covers as 16 MiB hold for a grid, 32 MiB for hovering.
fn quota(usage: Usage) -> usize {
    match usage {
        Some(Detail::Grid) => 256,
        Some(Detail::Column) => 64,
        Some(Detail::WideColumn) => 16,
        None => 32,
    }
}

#[derive(Default)]
struct Cache {
    entries: VecDeque<(String, FileStamp, Arc<RenderImage>, Usage)>,
    revision: u64,
}
#[cfg(not(test))]
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
#[cfg(test)]
use tests::CACHE;
static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();

pub(crate) fn diagnostic_snapshot() -> Option<(usize, usize)> {
    let Some(cache) = CACHE.get() else {
        return Some((0, 0));
    };
    cache.try_lock().ok().map(|cache| {
        let mut unique = std::collections::HashSet::new();
        cache
            .entries
            .iter()
            .filter(|(_, _, image, _)| unique.insert(image.id))
            .fold((0, 0), |(count, bytes), (_, _, image, _)| {
                (count + 1, bytes + image.as_bytes(0).map_or(0, <[u8]>::len))
            })
    })
}

pub(crate) fn share(image: Arc<RenderImage>) -> Arc<RenderImage> {
    let key = pixels_key(&image);
    POOL.get_or_init(Default::default)
        .lock()
        .unwrap()
        .share(key, image)
}

pub(crate) fn invalidate(path: &str) {
    if let Some(cache) = CACHE.get() {
        let mut cache = cache.lock().unwrap();
        cache.revision = cache.revision.wrapping_add(1);
        cache.entries.retain(|(source, _, _, _)| source != path);
    }
}

pub(crate) fn clear() {
    if let Some(cache) = CACHE.get() {
        let mut cache = cache.lock().unwrap();
        cache.revision = cache.revision.wrapping_add(1);
        cache.entries.clear();
    }
}

pub(crate) fn load(path: &str) -> Result<Arc<RenderImage>, String> {
    with_cache(path, None, None, || {
        let pixels = extract(Path::new(path), false)?;
        Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
    })
}

/// The cover for a grid at this detail, or larger; `load_grid` keeps what is made of it.
pub(crate) fn thumbnail_pixels(path: &Path, detail: Detail) -> Result<RgbaImage, String> {
    extract(path, detail == Detail::Grid)
}

fn extract(path: &Path, small: bool) -> Result<RgbaImage, String> {
    crate::platform::platform()
        .audio_cover(path, small)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No embedded audio cover".into())
}

/// Keep decoded grid pixels across card leases, including disk-cache hits.
pub(crate) fn load_grid(
    path: &str,
    detail: Detail,
    expected: Option<&FileStamp>,
    load: impl FnOnce() -> Result<Arc<RenderImage>, String>,
) -> Result<Arc<RenderImage>, String> {
    with_cache(path, Some(detail), expected, load)
}

/// UI hint only: source validation stays on the loading worker.
pub(crate) fn may_have_cached(path: &str) -> bool {
    CACHE.get().is_some_and(|cache| match cache.try_lock() {
        Ok(cache) => cache
            .entries
            .iter()
            .any(|entry| entry.0 == path && entry.3.is_none()),
        Err(std::sync::TryLockError::WouldBlock) => true,
        Err(_) => false,
    })
}

fn with_cache(
    path: &str,
    usage: Usage,
    expected: Option<&FileStamp>,
    load: impl FnOnce() -> Result<Arc<RenderImage>, String>,
) -> Result<Arc<RenderImage>, String> {
    let stamp = || {
        std::fs::metadata(path)
            .map_err(|error| error.to_string())
            .map(|metadata| FileStamp::from_metadata(&metadata))
    };
    let before = stamp()?;
    if expected.is_some_and(|expected| Some(expected) != before.as_ref()) {
        return Err("Thumbnail source changed since listing".into());
    }
    let cache = CACHE.get_or_init(Default::default);
    let revision = {
        let mut cache = cache.lock().unwrap();
        if let Some(index) = cache
            .entries
            .iter()
            .position(|(source, _, _, kept)| source == path && *kept == usage)
        {
            let entry = cache.entries.remove(index).unwrap();
            if Some(&entry.1) == before.as_ref() {
                let image = entry.2.clone();
                cache.entries.push_back(entry);
                return Ok(image);
            }
        }
        cache.revision
    };
    let image = load()?;
    if stamp()? != before {
        return Err("Audio cover source changed during loading".into());
    }
    let image = share(image);
    if usage.is_none() {
        crate::preview_budget::admit(&image)?;
    }
    let mut cache = cache.lock().unwrap();
    if cache.revision == revision {
        if let Some(stamp) = before {
            cache
                .entries
                .retain(|(source, _, _, kept)| source != path || *kept != usage);
            while cache
                .entries
                .iter()
                .filter(|entry| entry.3 == usage)
                .count()
                >= quota(usage)
            {
                let oldest = cache
                    .entries
                    .iter()
                    .position(|entry| entry.3 == usage)
                    .unwrap();
                cache.entries.remove(oldest);
            }
            cache
                .entries
                .push_back((path.to_owned(), stamp, image.clone(), usage));
        }
    }
    Ok(image)
}

#[cfg(test)]
#[path = "audio_covers/tests.rs"]
mod tests;
