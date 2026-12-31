//! Videos of a camera or an iPhone, which only gives a file whole: it gives no other
//! meanwhile, and an iPhone may convert them first, often in vain. The picture the device
//! keeps stands for them, until the user plays one or stays on a short one.
use crate::platform::platform;
use gpui::{RenderImage, SvgRenderer};
use oxyde_fs::commands::portable::VIEWED_BYTES;
use oxyde_platform_api::models::FileEntry;
use std::path::Path;
use std::sync::Arc;

/// About two seconds of USB 2, past which the wait is announced.
const LONG: u64 = 64 << 20;
/// What an iPhone gives in a second.
const SPEED: u64 = 30_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// The device converts it, for seconds and often in vain.
    Converted,
    /// Read in about so many seconds.
    Long(u64),
    Short,
    /// More than the Viewer copies to the computer: an application may open it.
    TooLarge,
}

impl Held {
    /// Whether the Viewer may play it by itself: it holds the device for two seconds at most.
    pub(crate) fn starts_alone(self) -> bool {
        self == Self::Short
    }
}

/// Why the video at `path`, of `size` bytes, waits for the user, if it does. Blocking on Windows.
pub(crate) fn held(path: &str, size: u64) -> Option<Held> {
    if size > VIEWED_BYTES && crate::portable_previews::on_device(path) {
        return Some(Held::TooLarge);
    }
    let (platform, path) = (platform(), Path::new(path));
    let whole = platform.gives_files_whole(path);
    whole.then(|| reason(platform.converts_media(path), size))
}

fn reason(converts: bool, size: u64) -> Held {
    match (converts, size) {
        (true, _) => Held::Converted,
        (false, size) if size > LONG => Held::Long(size.div_ceil(SPEED)),
        (false, _) => Held::Short,
    }
}

/// The picture that stands for the video, the one of the grid: once on disk, it does not wait
/// for a device busy with another file. Blocking.
pub(crate) fn picture(
    video: &FileEntry,
    renderer: &SvgRenderer,
) -> Result<Arc<RenderImage>, String> {
    use crate::preview_disk::{load_device_grid, load_grid};
    let (path, stamp) = (&video.path, video.content_stamp.as_ref());
    let shared = if crate::portable_previews::on_device(path) {
        let never = Arc::default();
        load_device_grid(
            path,
            video.size,
            video.modified,
            Default::default(),
            never,
            renderer,
        )?
    } else {
        load_grid(path, stamp, false, Default::default(), renderer)?
    };
    own(&shared)
}

/// A copy of a picture of the grid, which the grid does not release.
pub(crate) fn own(shared: &RenderImage) -> Result<Arc<RenderImage>, String> {
    let picture = crate::preview_disk::first_frame(shared).ok_or("Missing frame")?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

/// The picture shown when hovering such a video; None for any other.
pub(crate) async fn hovered(
    path: &str,
    renderer: &SvgRenderer,
) -> Option<Result<Arc<RenderImage>, String>> {
    let device = crate::portable_previews::on_device(path);
    if !device && !platform().gives_files_whole(Path::new(path)) {
        return None;
    }
    let (path, renderer) = (path.to_owned(), renderer.clone());
    let shown = crate::preview_jobs::load_hover(move || {
        if !platform().gives_files_whole(Path::new(&path)) {
            return Ok(None);
        }
        let video = match device {
            true => platform()
                .portable_entry(&path)
                .map_err(|error| error.to_string())?,
            false => FileEntry {
                path,
                ..Default::default()
            },
        };
        let picture = picture(&video, &renderer)?;
        crate::preview_budget::admit(&picture)?;
        Ok::<_, String>(Some(picture))
    });
    shown.await.transpose()
}

#[cfg(test)]
#[path = "held_videos/tests/reasons.rs"]
mod tests;
