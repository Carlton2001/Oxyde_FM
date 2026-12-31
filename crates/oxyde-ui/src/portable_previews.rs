//! Previews of the files of a phone or a camera without a path (Windows), which no decoder can
//! open where they are: the grid reads them, some of them, or the thumbnail the device keeps;
//! the hover makes a copy, as the Viewer does of any file it shows (`app/viewer/portable.rs`).
use crate::components::icons::{get_preview_type, PreviewType};
use crate::image_preview::PreviewError;
use crate::preview_disk::Detail;
use gpui::{RenderImage, SvgRenderer};
use image::RgbaImage;
use oxyde_fs::commands::portable::{
    preview_copy, thumbnail, ThumbnailSource, PREVIEW_BYTES, WHOLE_BYTES,
};
use oxyde_platform_api::models::FileEntry;
use oxyde_platform_api::platform::video_thumbnail;
use std::borrow::Cow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub(crate) fn on_device(path: &str) -> bool {
    crate::platform::platform().is_portable_path(path)
}

/// Whether the file is shown when hovered: from its copy, or for a song its tags. A video too
/// large to be copied shows one image.
pub(crate) fn has_preview(file: &FileEntry) -> bool {
    let shown = match get_preview_type(&file.name) {
        PreviewType::Audio | PreviewType::Video => true,
        PreviewType::None => false,
        _ => file.size <= PREVIEW_BYTES,
    };
    shown && !file.is_dir && on_device(&file.path)
}

/// What the thumbnail of a file is made from, in the order tried. A device may keep one of
/// formats Oxyde cannot decode. It may lie on its side, where the file says how to turn it.
/// A device that only gives files `whole` would take seconds for each video.
fn sources(name: &str, size: u64, whole: bool) -> &'static [ThumbnailSource] {
    use ThumbnailSource::{Cover, Device, Frame, Whole};
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    let photo = extension.is_some_and(|extension| {
        ["avif", "dng", "tif", "tiff"]
            .iter()
            .any(|photo| extension.eq_ignore_ascii_case(photo))
    });
    match get_preview_type(name) {
        PreviewType::Image if size <= WHOLE_BYTES => &[Whole, Device],
        PreviewType::Pdf if size <= WHOLE_BYTES => &[Whole],
        PreviewType::Image => &[Device],
        PreviewType::Audio => &[Cover],
        PreviewType::Video if whole => &[Device],
        PreviewType::Video => &[Frame, Device],
        _ if photo => &[Device],
        _ => &[],
    }
}

pub(crate) fn has_thumbnail(file: &FileEntry) -> bool {
    !file.is_dir && !sources(&file.name, file.size, false).is_empty() && on_device(&file.path)
}

/// The thumbnail of the file at `path`, of `size` bytes. Blocking.
pub(crate) fn thumbnail_pixels(
    path: &str,
    size: u64,
    detail: Detail,
    cancel: Arc<AtomicBool>,
    renderer: &SvgRenderer,
) -> Result<RgbaImage, String> {
    let mut failure = "No thumbnail".to_string();
    let whole = get_preview_type(path) == PreviewType::Video
        && crate::platform::platform().gives_files_whole(Path::new(path));
    for source in sources(path, size, whole) {
        match pixels(path, *source, Some(detail), cancel.clone(), renderer) {
            Ok(pixels) => return Ok(pixels),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

fn pixels(
    path: &str,
    source: ThumbnailSource,
    // None when hovered.
    detail: Option<Detail>,
    cancel: Arc<AtomicBool>,
    renderer: &SvgRenderer,
) -> Result<RgbaImage, String> {
    let copy = thumbnail(path, source, cancel).map_err(|error| error.to_string())?;
    let file = copy.path().to_string_lossy().into_owned();
    let platform = crate::platform::platform();
    match source {
        ThumbnailSource::Cover => platform
            .audio_cover(copy.path(), detail == Some(Detail::Grid))
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "No embedded audio cover".into()),
        // Not the Shell's handler, which may look for its image where nothing was copied.
        ThumbnailSource::Frame => video_thumbnail::grid_frame(file, |file, on_frame| {
            platform.video_frames(file, on_frame, Box::new(|| false))
        })
        .map_err(|error| error.to_string()),
        ThumbnailSource::Whole if get_preview_type(path) == PreviewType::Pdf => platform
            .pdf_grid_thumbnail(file)
            .map_err(|error| error.to_string()),
        ThumbnailSource::Whole | ThumbnailSource::Device => {
            let detail = detail.unwrap_or_default();
            let image = crate::image_preview::load_thumbnail(copy.path(), detail, renderer)
                .map_err(|error| error.to_string())?
                .image;
            crate::preview_disk::first_frame(&image).ok_or_else(|| "Missing frame".into())
        }
    }
}

/// The hovered song's cover, or image of a video too large to be copied.
pub(crate) async fn hovered_image(
    path: String,
    kind: PreviewType,
    renderer: SvgRenderer,
) -> Result<Arc<RenderImage>, String> {
    let sources: &[_] = match kind {
        PreviewType::Audio => &[ThumbnailSource::Cover],
        _ => &[ThumbnailSource::Frame, ThumbnailSource::Device],
    };
    let awaited = Awaited::default();
    let cancel = awaited.cancel();
    let image = crate::preview_jobs::load_hover(move || {
        let mut found = Err(String::new());
        for source in sources {
            found = found.or_else(|_| pixels(&path, *source, None, cancel.clone(), &renderer));
        }
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(found?)]));
        crate::preview_budget::admit(&image)?;
        Ok::<_, String>(image)
    })
    .await;
    drop(awaited);
    image
}

/// Copies the hovered file to show it.
pub(crate) async fn hovered_copy(path: String) -> Result<String, String> {
    let awaited = Awaited::default();
    let cancel = awaited.cancel();
    let copy = crate::preview_jobs::load_hover(move || {
        readable(Path::new(&path), cancel).map(|copy| copy.to_string_lossy().into_owned())
    })
    .await;
    drop(awaited);
    copy
}

/// Gives up the transfer of a preview that is no longer awaited, once dropped.
#[derive(Default)]
pub(crate) struct Awaited(Arc<AtomicBool>);

impl Awaited {
    pub(crate) fn cancel(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}

impl Drop for Awaited {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Where the file at `path` can be decoded: there, or in its copy. Blocking.
pub(crate) fn readable(
    path: &Path,
    cancel: Arc<AtomicBool>,
) -> Result<Cow<'_, Path>, PreviewError> {
    match path.to_str().filter(|path| on_device(path)) {
        Some(on_device) => preview_copy(on_device, PREVIEW_BYTES, cancel, &AtomicU64::new(0))
            .map(Cow::Owned)
            .map_err(|error| PreviewError::Read(error.to_string())),
        None => Ok(Cow::Borrowed(path)),
    }
}

#[cfg(test)]
#[path = "portable_previews/tests/offered.rs"]
mod tests;
