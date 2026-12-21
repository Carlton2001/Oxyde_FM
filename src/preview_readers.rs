//! Self-worker dispatch. Called only after the start gate and runtime setup.
use crate::utils::preview_protocol::Reply;
use std::path::Path;

/// Internal worker dispatch; never called by the UI to bypass process isolation.
pub fn local_preview_worker_reply(mode: &str, path: &Path) -> Reply {
    #[cfg(not(target_os = "windows"))]
    if let Some(reply) = linux::portable_reply(mode, path) {
        return reply;
    }
    crate::platform::platform().decode_preview_worker(mode, path)
}

#[cfg(not(target_os = "windows"))]
mod linux {
    use super::*;
    use oxyde_preview::utils::{audio_metadata, office_document::search, office_preview};
    use oxyde_preview_protocol::office;
    use std::fs::File;
    use std::io;
    use std::time::Instant;

    pub(super) fn portable_reply(mode: &str, path: &Path) -> Option<Reply> {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        Some(match mode {
            "office-document" => office::reply(
                File::open(path)
                    .map_err(Into::into)
                    .and_then(|file| office_preview::document(file, extension)),
            )
            .into(),
            "office-search" => office_search_reply(path, extension),
            "audio-cover" | "audio-cover-thumbnail" => {
                cover_reply(path, mode == "audio-cover-thumbnail")
            }
            _ => return None,
        })
    }

    fn office_search_reply(path: &Path, extension: &str) -> Reply {
        let started = Instant::now();
        let parsed = File::open(path).and_then(|file| {
            search::extract(file, extension, &|| {
                if started.elapsed() >= office::search::DEADLINE {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                Ok(())
            })
        });
        office::search::reply(parsed).into()
    }

    /// An empty text says that a valid file has no cover.
    fn cover_reply(path: &Path, thumbnail: bool) -> Reply {
        let cover = File::open(path).and_then(|file| audio_metadata::read_cover(file, thumbnail));
        match cover {
            Ok(None) => Reply::Text(String::new()),
            Ok(Some(cover)) => {
                match image::RgbaImage::from_raw(cover.width, cover.height, cover.pixels) {
                    Some(image) => Reply::Images {
                        frames: vec![image::Frame::new(image)],
                        limited: false,
                        natural_size: None,
                    },
                    None => Reply::Error {
                        limit: false,
                        detail: "Invalid audio cover pixels".into(),
                    },
                }
            }
            Err(error) => Reply::Error {
                limit: false,
                detail: error.to_string(),
            },
        }
    }
}
