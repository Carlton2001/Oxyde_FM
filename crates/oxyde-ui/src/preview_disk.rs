//! Compact disk thumbnails for the grid; tooltip previews remain RAM-only.
use gpui::{RenderImage, SvgRenderer};
use image::{Frame, RgbaImage};
use oxyde_platform_api::models::FileStamp as Stamp;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
};

const SIDE: u32 = oxyde_preview::utils::image_preview_decode::POLICY.output_side;
const MAX_BYTES: usize = 24 * 1024;
const MARKER: &[u8; 8] = b"OXYDEpv2";
mod audio_refs;
pub(crate) mod writer;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// How large a thumbnail is made: each has its own file on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Detail {
    #[default]
    Grid,
    /// A narrow column of the gallery.
    Column,
    /// A wide one, or a narrow one of a dense screen.
    WideColumn,
}

impl Detail {
    /// For a column of the gallery, `width` physical pixels wide.
    pub(crate) fn for_column(width: f32) -> Self {
        if width <= Self::Column.side() as f32 {
            Self::Column
        } else {
            Self::WideColumn
        }
    }
    fn side(self) -> u32 {
        match self {
            Self::Grid => 128,
            Self::Column => 256,
            Self::WideColumn => 512,
        }
    }
    /// Photos take 20 to 80 KiB for the gallery; only a transparent picture comes near this.
    fn max_bytes(self) -> usize {
        if self == Self::Grid {
            MAX_BYTES
        } else {
            1024 * 1024
        }
    }
}

fn generation_lock(key: Option<&Key>) -> Option<Arc<Mutex<()>>> {
    static LOCKS: OnceLock<Mutex<std::collections::HashMap<PathBuf, Weak<Mutex<()>>>>> =
        OnceLock::new();
    let key = key?;
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    locks.retain(|_, lock| lock.strong_count() > 0);
    let lock = locks
        .get(&key.file)
        .and_then(Weak::upgrade)
        .unwrap_or_else(|| Arc::new(Mutex::new(())));
    locks.insert(key.file.clone(), Arc::downgrade(&lock));
    Some(lock)
}

fn read_stamp(path: &Path) -> Option<Stamp> {
    Stamp::from_metadata(&std::fs::metadata(path).ok()?)
}
struct Key {
    source: PathBuf,
    stamp: Stamp,
    file: PathBuf,
    side: u32,
    max_bytes: usize,
    shared_audio: bool,
    /// A file of a phone: `stamp` is what its folder's listing tells, not read again.
    on_device: bool,
}
#[derive(Clone)]
struct Pixels {
    bgra: RgbaImage,
    animated: bool,
    limited: bool,
}
impl Key {
    fn new(source: &Path, stamp: &Stamp, kind: &str, detail: Detail) -> Option<Self> {
        Self::in_root(
            source,
            stamp,
            kind,
            detail,
            &oxyde_platform_api::app_paths::cache_dir()?.join("thumbnails"),
        )
    }
    fn in_root(
        source: &Path,
        stamp: &Stamp,
        kind: &str,
        detail: Detail,
        root: &Path,
    ) -> Option<Self> {
        let source = std::path::absolute(source).ok()?;
        let side = detail.side();
        let key = blake3::hash(
            format!(
                "compact-preview-v2|{side}|{kind}|{source:?}|{}|{:?}",
                stamp.length, stamp.modified
            )
            .as_bytes(),
        );
        Some(Self {
            source,
            stamp: stamp.clone(),
            file: root.join(format!("{}.jpg", key.to_hex())),
            side,
            max_bytes: detail.max_bytes(),
            shared_audio: kind.starts_with("grid-audio-cover"),
            on_device: false,
        })
    }
    fn for_device(source: &str, size: u64, modified: u64, detail: Detail, root: &Path) -> Self {
        let side = detail.side();
        let key = blake3::hash(
            format!("compact-preview-v2|{side}|grid-device|{source}|{size}|{modified}").as_bytes(),
        );
        Self {
            source: source.into(),
            stamp: Stamp {
                length: size,
                modified: std::time::UNIX_EPOCH + std::time::Duration::from_millis(modified),
            },
            file: root.join(format!("{}.jpg", key.to_hex())),
            side,
            max_bytes: detail.max_bytes(),
            shared_audio: false,
            on_device: true,
        }
    }
    fn valid(&self) -> bool {
        self.on_device || read_stamp(&self.source).as_ref() == Some(&self.stamp)
    }
    /// The entry of the revision `stamp` tells: the caller checks that the source still
    /// has it.
    fn read(&self) -> Option<Pixels> {
        if let Some(pixels) = writer::pending(&self.file) {
            return Some(pixels);
        }
        let file = crate::platform::platform()
            .read_cache_file(&self.file)
            .or_else(|_| crate::platform::platform().read_cache_file(&self.png_file()))
            .ok()?;
        let mut bytes = Vec::new();
        file.take(self.max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if self.shared_audio {
            bytes = audio_refs::resolve(&self.file, bytes, self.max_bytes)?;
        }
        if bytes.len() > self.max_bytes || bytes.len() < 10 {
            return None;
        }
        let trailer = &bytes[bytes.len() - 10..];
        if &trailer[..8] != MARKER || trailer[8] > 1 || trailer[9] > 1 {
            return None;
        }
        let (animated, limited) = (trailer[8] != 0, trailer[9] != 0);
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes[..bytes.len() - 10]))
            .with_guessed_format()
            .ok()?;
        if !matches!(
            reader.format(),
            Some(image::ImageFormat::Jpeg | image::ImageFormat::Png)
        ) {
            return None;
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(self.side);
        limits.max_image_height = Some(self.side);
        limits.max_alloc = Some(8 * 1024 * 1024);
        reader.limits(limits);
        let mut bgra = reader.decode().ok()?.to_rgba8();
        for pixel in bgra.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Pixels {
            bgra,
            animated,
            limited,
        })
    }
    fn png_file(&self) -> PathBuf {
        self.file.with_file_name(format!(
            "{}_large.png",
            self.file.file_stem().unwrap().to_string_lossy()
        ))
    }
    /// Hands the pixels to the writer once the source is known not to have changed while
    /// they were made. Checked here, not by the writer: an unreachable share would hold it.
    fn persist(self, generation: Option<u64>, pixels: Pixels) {
        if self.valid() {
            writer::enqueue(generation, self, pixels);
        }
    }
    fn write(&self, pixels: &Pixels) {
        let result = (|| -> std::io::Result<()> {
            let mut rgba = pixels.bgra.clone();
            if rgba.width() > SIDE || rgba.height() > SIDE {
                return Err(std::io::Error::other("Oversized shared preview"));
            }
            for pixel in rgba.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            let rgba = if rgba.width() > self.side || rgba.height() > self.side {
                image::DynamicImage::ImageRgba8(rgba)
                    .resize(self.side, self.side, image::imageops::FilterType::Triangle)
                    .to_rgba8()
            } else {
                rgba
            };
            let transparent = rgba.pixels().any(|pixel| pixel.0[3] != 255);
            let destination = if transparent {
                self.png_file()
            } else {
                self.file.clone()
            };
            let mut bytes = Vec::new();
            if transparent {
                image::DynamicImage::ImageRgba8(rgba)
                    .write_to(
                        &mut std::io::Cursor::new(&mut bytes),
                        image::ImageFormat::Png,
                    )
                    .map_err(std::io::Error::other)?;
            } else {
                let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 75)
                    .encode_image(&image::DynamicImage::ImageRgb8(rgb))
                    .map_err(std::io::Error::other)?;
            }
            bytes.extend_from_slice(MARKER);
            bytes.push(u8::from(pixels.animated));
            bytes.push(u8::from(pixels.limited));
            if bytes.len() > self.max_bytes {
                return Err(std::io::Error::other(
                    "Shared preview exceeds cache entry budget",
                ));
            }
            if self.shared_audio {
                audio_refs::publish(&self.file, &bytes, self.max_bytes)
            } else {
                publish_cache_bytes(&destination, &bytes)
            }
        })();
        if let Err(error) = result {
            log::warn!("Cannot persist shared preview: {error}");
        }
    }
}

fn publish_cache_bytes(destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = destination.with_file_name(format!(
        "{}.{}.{}.tmp",
        destination.file_stem().unwrap().to_string_lossy(),
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    crate::platform::platform()
        .write_preview_cache(destination, &temporary, &mut |file| file.write_all(bytes))
}

pub(crate) fn first_frame(image: &RenderImage) -> Option<RgbaImage> {
    let size = image.size(0);
    RgbaImage::from_raw(
        size.width.0 as u32,
        size.height.0 as u32,
        image.as_bytes(0)?.to_vec(),
    )
}

/// All metadata checks and decoding in this function run on a preview worker.
pub(crate) fn load_grid(
    path: &str,
    expected: Option<&Stamp>,
    audio: bool,
    detail: Detail,
    renderer: &SvgRenderer,
) -> Result<Arc<RenderImage>, String> {
    let load = || {
        checked_grid_image(Path::new(path), expected, detail, |stamp| {
            load_grid_pixels(path, stamp, audio, detail, renderer)
        })
    };
    if audio {
        crate::audio_covers::load_grid(path, detail, expected, load)
    } else {
        load()
    }
}

/// The thumbnail of a file of a phone, unless an earlier visit left it on disk.
pub(crate) fn load_device_grid(
    path: &str,
    size: u64,
    modified: u64,
    detail: Detail,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    renderer: &SvgRenderer,
) -> Result<Arc<RenderImage>, String> {
    let key = oxyde_platform_api::app_paths::cache_dir()
        .map(|cache| Key::for_device(path, size, modified, detail, &cache.join("thumbnails")));
    let bgra = match key.as_ref().and_then(Key::read) {
        Some(cached) => cached.bgra,
        None => {
            let generation = writer::generation();
            let bgra =
                crate::portable_previews::thumbnail_pixels(path, size, detail, cancel, renderer)?;
            let pixels = Pixels {
                bgra: sized(bgra, detail),
                animated: false,
                limited: false,
            };
            if let Some(key) = key {
                key.persist(generation, pixels.clone());
            }
            pixels.bgra
        }
    };
    // The songs of an album have one cover.
    let image = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));
    Ok(crate::audio_covers::share(image))
}

/// The thumbnail already on disk for this revision, if any. A cover shares its image with
/// other files through `load_grid`, which alone reads it.
pub(crate) fn cached_grid(
    path: &str,
    expected: Option<&Stamp>,
    detail: Detail,
) -> Result<Arc<RenderImage>, String> {
    let kind = grid_kind(path, false);
    let path = Path::new(path);
    cached_image(path, expected, detail, |stamp| {
        Key::new(path, stamp, kind, detail)
    })
}

fn cached_image(
    path: &Path,
    expected: Option<&Stamp>,
    detail: Detail,
    key: impl FnOnce(&Stamp) -> Option<Key>,
) -> Result<Arc<RenderImage>, String> {
    checked_grid_image(path, expected, detail, |stamp| {
        stamp
            .and_then(key)
            .and_then(|key| key.read())
            .map(|pixels| pixels.bgra)
            .ok_or_else(|| "No cached thumbnail".into())
    })
}

fn grid_kind(path: &str, audio: bool) -> &'static str {
    use crate::components::icons::{get_preview_type, PreviewType};
    if audio {
        return "grid-audio-cover-v2";
    }
    match get_preview_type(path) {
        PreviewType::Pdf => "grid-pdf",
        PreviewType::Video => "grid-video-2s-upright",
        _ => "grid-image",
    }
}

fn checked_grid_image(
    path: &Path,
    expected: Option<&Stamp>,
    detail: Detail,
    load: impl FnOnce(Option<&Stamp>) -> Result<RgbaImage, String>,
) -> Result<Arc<RenderImage>, String> {
    checked_grid_image_with_metadata(
        expected,
        detail,
        || {
            let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
            Ok((metadata.len(), Stamp::from_metadata(&metadata)))
        },
        load,
    )
}

fn checked_grid_image_with_metadata(
    expected: Option<&Stamp>,
    detail: Detail,
    mut metadata: impl FnMut() -> Result<(u64, Option<Stamp>), String>,
    load: impl FnOnce(Option<&Stamp>) -> Result<RgbaImage, String>,
) -> Result<Arc<RenderImage>, String> {
    let before = metadata()?;
    if expected.is_some_and(|expected| Some(expected) != before.1.as_ref()) {
        return Err("Thumbnail source changed since listing".into());
    }
    let pixels = load(before.1.as_ref())?;
    if metadata()? != before {
        return Err("Thumbnail source changed during loading".into());
    }
    if pixels.width() > detail.side() || pixels.height() > detail.side() {
        return Err("Thumbnail exceeds grid pixel envelope".into());
    }
    // Independent of the tooltip budget. The card lease owns this one-frame image,
    // of at most `detail.side()` each way, until its last visible use is released.
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

fn sized(image: RgbaImage, detail: Detail) -> RgbaImage {
    let side = detail.side();
    if image.width() <= side && image.height() <= side {
        return image;
    }
    image::DynamicImage::ImageRgba8(image)
        .resize(side, side, image::imageops::FilterType::Triangle)
        .to_rgba8()
}

fn load_grid_pixels(
    path: &str,
    stamp: Option<&Stamp>,
    audio: bool,
    detail: Detail,
    renderer: &SvgRenderer,
) -> Result<RgbaImage, String> {
    let kind = grid_kind(path, audio);
    let (pdf, video) = (kind == "grid-pdf", kind == "grid-video-2s-upright");
    let key = stamp.and_then(|stamp| Key::new(Path::new(path), stamp, kind, detail));
    let lease = generation_lock(key.as_ref());
    let _guard = lease.as_ref().map(|lock| {
        lock.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    });
    let pixels = if let Some(cached) = key.as_ref().and_then(Key::read) {
        cached.bgra
    } else {
        let generation = writer::generation();
        // Reuse only a valid RAM preview; browsing never creates a disk preview.
        let source = if audio {
            crate::audio_covers::thumbnail_pixels(Path::new(path), detail)?
        } else if video {
            // Hover keeps the first frames, not the one at two seconds.
            let platform = crate::platform::platform();
            if detail == Detail::Grid {
                platform.video_grid_thumbnail(path.into())
            } else {
                platform.video_gallery_thumbnail(path.into())
            }
            .map_err(|error| error.to_string())?
        } else if let Some(image) = crate::components::tooltip::cached_media_pixels(path, pdf) {
            first_frame(&image).ok_or("Missing cached preview frame")?
        } else if pdf {
            crate::platform::platform()
                .pdf_grid_thumbnail(path.into())
                .map_err(|error| error.to_string())?
        } else {
            first_frame(
                &crate::image_preview::load_thumbnail(Path::new(path), detail, renderer)
                    .map_err(|error| error.to_string())?
                    .image,
            )
            .ok_or("Missing grid preview frame")?
        };
        let pixels = sized(source, detail);
        if let Some(key) = key {
            let bgra = pixels.clone();
            key.persist(
                generation,
                Pixels {
                    bgra,
                    animated: false,
                    limited: false,
                },
            );
        }
        pixels
    };
    Ok(pixels)
}

#[cfg(test)]
#[path = "preview_disk/tests/persistence.rs"]
mod tests;

#[cfg(test)]
#[path = "preview_disk/tests/grid_revision.rs"]
mod grid_revision_tests;

#[cfg(test)]
#[path = "preview_disk/tests/audio.rs"]
mod audio_tests;
