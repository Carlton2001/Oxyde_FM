//! The small pictures a camera keeps of its videos. GVfs only gives whole files over PTP: an
//! iPhone gives a picture in 20 ms, where it takes seconds to convert the video, or fails to.
use super::library::{gio, GError};
use super::{failure, file_at, on_camera, Owned};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// An iPhone's takes 8 KiB.
const LARGEST: usize = 4 << 20;
/// Pixels asked for: a camera gives its only one.
const SIDE: i32 = 160;

/// A picture in memory, in a folder no other user enters, removed when dropped.
pub(in super::super) struct Kept(PathBuf);

impl Kept {
    pub(in super::super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The picture the camera holding `path` keeps of it; None elsewhere than on a camera.
pub(in super::super) fn of(path: &Path) -> Option<io::Result<Kept>> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    if !on_camera(path) {
        return None;
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("oxyde-thumbnail-{}-{number}", std::process::id());
    let kept = Kept(dirs::runtime_dir()?.join(name));
    let written = read(path)
        .map_err(io::Error::other)
        .and_then(|picture| std::fs::write(kept.path(), picture));
    Some(written.map(|()| kept))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let gio = gio().ok_or("GIO unavailable")?;
    let (file, _) = file_at(gio, path).ok_or("Invalid path")?;
    let nothing = std::ptr::null_mut();
    let mut error: *mut GError = std::ptr::null_mut();
    // SAFETY: GIO filled the error of the call that just failed.
    let failed = |error: *mut GError| match error.is_null() {
        true => "Unknown failure".to_string(),
        false => unsafe { failure(gio, error) }.message,
    };
    // SAFETY: live objects, each released once read; the icon belongs to `info`.
    unsafe {
        let attribute = c"preview::icon".as_ptr();
        let info = (gio.g_file_query_info)(file.1, attribute, 0, nothing, &mut error);
        let info = Owned::new(gio, info).ok_or_else(|| failed(error))?;
        let icon = (gio.g_file_info_get_attribute_object)(info.1, attribute);
        if icon.is_null() {
            return Err("No thumbnail".into());
        }
        let stream = (gio.g_loadable_icon_load)(icon, SIDE, nothing.cast(), nothing, &mut error);
        let stream = Owned::new(gio, stream).ok_or_else(|| failed(error))?;
        let mut picture = Vec::new();
        let mut piece = vec![0_u8; 64 << 10];
        loop {
            let length = (gio.g_input_stream_read)(
                stream.1,
                piece.as_mut_ptr().cast(),
                piece.len(),
                nothing,
                &mut error,
            );
            match usize::try_from(length) {
                Err(_) => return Err(failed(error)),
                Ok(0) if picture.is_empty() => return Err("Empty thumbnail".into()),
                Ok(0) => return Ok(picture),
                Ok(length) => picture.extend_from_slice(&piece[..length]),
            }
            if picture.len() > LARGEST {
                return Err("Oversized thumbnail".into());
            }
        }
    }
}

#[cfg(test)]
#[path = "kept_thumbnails/tests/camera.rs"]
mod tests;
