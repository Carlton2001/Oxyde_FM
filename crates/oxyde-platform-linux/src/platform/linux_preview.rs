//! Images, Office documents and audio tags decoded in a confined worker, as glycin
//! loads images for Nautilus: a hostile file only reaches that process. One worker per
//! request, so a compromised decoder never sees the next document.
use super::linux_worker::Worker;
use super::thumbnails;
use crate::models::CommandError;
use crate::utils::preview_protocol::{self, Reply};
use oxyde_preview_protocol::office;
use std::io;
use std::path::Path;
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

const MEMORY_BYTES: u64 = 512 * 1024 * 1024;
const VIEWER_MEMORY_BYTES: u64 = 1024 * 1024 * 1024;
const COVER_MEMORY_BYTES: u64 = 256 * 1024 * 1024;
pub const DEADLINE: Duration = Duration::from_secs(15);
const VIEWER_DEADLINE: Duration = Duration::from_secs(30);
/// Content search does not wait behind itself for longer than one document may take.
static SEARCH_SLOT: Mutex<()> = Mutex::new(());

pub(super) fn run(mode: &str, path: &Path) -> io::Result<Vec<u8>> {
    // A name that is not UTF-8 arrives as `path_text` writes it; no Unix path holds NUL.
    let path = match path.to_str() {
        Some(text) if crate::utils::path_text::is_encoded(text) => {
            crate::utils::path_text::decode(text)
        }
        _ => path.to_path_buf(),
    };
    run_in(&std::env::current_exe()?, mode, &path)
}

pub fn run_in(executable: &Path, mode: &str, path: &Path) -> io::Result<Vec<u8>> {
    let (memory, deadline, limit) = match mode {
        "image-viewer" => (
            VIEWER_MEMORY_BYTES,
            VIEWER_DEADLINE,
            preview_protocol::VIEWER_MAX_REPLY,
        ),
        "audio-cover" | "audio-cover-thumbnail" => {
            (COVER_MEMORY_BYTES, DEADLINE, preview_protocol::MAX_REPLY)
        }
        "audio-metadata" | "file-metadata" => (
            MEMORY_BYTES,
            DEADLINE,
            oxyde_preview_protocol::audio::MAX_REPLY,
        ),
        // The hover decoder's ceiling: 4K HEVC references stay in the worker.
        "video-grid" | "video-gallery" => {
            (VIEWER_MEMORY_BYTES, DEADLINE, preview_protocol::MAX_REPLY)
        }
        _ => (MEMORY_BYTES, DEADLINE, preview_protocol::MAX_REPLY),
    };
    let mut worker = Worker::start(executable, mode, Some(path), memory)?;
    worker
        .read_to_end(limit, Instant::now() + deadline)
        .map_err(|error| match error.kind() {
            // The interface recognizes this prefix to tell a timeout from a failure.
            io::ErrorKind::TimedOut => io::Error::new(
                io::ErrorKind::TimedOut,
                "PreviewWorkerTimeout: Preview exceeded its deadline",
            ),
            _ => error,
        })
}

/// The frame the grid or the gallery shows of a video: the one its server keeps, if any.
pub(super) fn video_thumbnail(path: &str, gallery: bool) -> Result<image::RgbaImage, CommandError> {
    let (side, kept_mode, mode) = if gallery {
        (512, "image-gallery", "video-gallery")
    } else {
        (128, "image-thumbnail", "video-grid")
    };
    let kept = super::linux_gio::kept_thumbnails::of(&crate::utils::path_text::decode(path));
    let bytes = match kept.transpose()? {
        Some(kept) => run(kept_mode, kept.path()),
        None => run(mode, Path::new(path)),
    }?;
    let limits = preview_protocol::Limits {
        pixels: (side * side * 4) as usize,
        side,
    };
    match preview_protocol::decode_with(&bytes, limits)? {
        Reply::Images { mut frames, .. } if frames.len() == 1 => Ok(frames.remove(0).into_buffer()),
        Reply::Error { detail, .. } => Err(CommandError::Other(detail)),
        _ => Err(CommandError::Other(
            "Unexpected video thumbnail reply".into(),
        )),
    }
}

pub(super) fn office_search(
    path: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<String> {
    let started = Instant::now();
    let _slot = loop {
        checkpoint()?;
        if started.elapsed() >= office::search::DEADLINE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match SEARCH_SLOT.try_lock() {
            Ok(slot) => break slot,
            // The slot guards no data: a panic that poisoned it left nothing to repair.
            Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    office_search_in(
        &std::env::current_exe()?,
        path,
        office::search::DEADLINE.saturating_sub(started.elapsed()),
        checkpoint,
    )
}

pub fn office_search_in(
    executable: &Path,
    path: &Path,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<String> {
    checkpoint()?;
    if std::fs::metadata(path)?.len() > office::search::MAX_SOURCE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut worker = Worker::start(executable, "office-search", Some(path), MEMORY_BYTES)?;
    let bytes = worker.read_to_end_checked(
        office::search::MAX_REPLY,
        Instant::now() + deadline,
        checkpoint,
    )?;
    checkpoint()?;
    office::search::decode(&bytes, || {
        io::Error::other("Unexpected Office search reply")
    })
}

/// Native modes left after the confined worker dispatches portable readers.
pub(super) fn reply(mode: &str, path: &Path) -> Reply {
    let image =
        |result: Result<image::RgbaImage, CommandError>| result.map_or_else(failure, one_frame);
    // The String-based readers decode what `path_text` writes: a name that is not UTF-8 too.
    let name = || Ok::<_, CommandError>(crate::utils::path_text::encode(path));
    match mode {
        "thumbnail" => image(name().and_then(thumbnails::get_thumbnail_uncached)),
        "office" => image(name().and_then(thumbnails::get_office_thumbnail_uncached)),
        "office-text" => office::reply(name().and_then(thumbnails::get_office_text_preview_local)),
        "video-grid" => image(super::linux_video::grid_frame(path, false)),
        "video-gallery" => image(super::linux_video::grid_frame(path, true)),
        _ => super::linux_pdf::decode(mode, path),
    }
}

fn failure(error: CommandError) -> Reply {
    Reply::Error {
        limit: false,
        detail: error.to_string(),
    }
}

fn one_frame(image: image::RgbaImage) -> Reply {
    Reply::Images {
        frames: vec![image::Frame::new(image)],
        limited: false,
        natural_size: None,
    }
}

#[cfg(test)]
#[path = "linux_preview/tests/worker.rs"]
mod tests;
