//! Fields read from the content of files, by the isolated preview worker.
use super::Field;
use crate::{platform::platform, utils::file_metadata::FileMetadata};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Media {
    Read(BTreeMap<Field, String>),
    /// No reader for this kind of file.
    Unsupported,
    Failed(String),
}

/// Only these reach the worker: starting it for each text file of a folder would be slow.
const READABLE: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "tif", "tiff", "webp", "bmp", "gif", "heic", "heif", "hif",
    "avif", "dng", "nef", "nrw", "cr2", "cr3", "arw", "sr2", "raf", "orf", "rw2", "pef", "srw",
    "xmp", "mp3", "flac", "m4a", "m4b", "ogg", "oga", "opus", "wav", "aac", "aif", "aiff", "ape",
    "wv", "mpc", "mp4", "m4v", "mov", "3gp", "mkv", "webm", "avi", "docx", "docm", "dotx", "xlsx",
    "xlsm", "pptx", "pptm", "ppsx", "odt", "ods", "odp", "odg", "pdf",
];

/// Files with this lowercase extension may hold fields.
pub fn readable(extension: &str) -> bool {
    READABLE.contains(&extension)
}

pub fn read_media(path: &Path) -> Media {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    if !readable(&extension.to_ascii_lowercase()) {
        return Media::Unsupported;
    }
    let reply = platform()
        .run_preview_worker("file-metadata", path)
        .and_then(|bytes| {
            let data: FileMetadata = serde_json::from_slice(&bytes)?;
            data.validate()?;
            Ok(data)
        });
    match reply {
        Ok(data) if data.known => Media::Read(fields(data)),
        Ok(_) => Media::Unsupported,
        Err(error) => Media::Failed(error.to_string()),
    }
}

fn fields(data: FileMetadata) -> BTreeMap<Field, String> {
    let mut fields = BTreeMap::new();
    let mut utc = None;
    for (name, value) in data.tags {
        if name == "taken_utc" {
            utc = Some(value);
        } else if let Ok(field) = serde_json::from_value::<Field>(name.into()) {
            fields.insert(field, value);
        }
    }
    // Most videos only keep universal time: the worker may not know the local zone.
    if let Some(utc) = utc.filter(|_| !fields.contains_key(&Field::Taken)) {
        if let Ok(time) = chrono::NaiveDateTime::parse_from_str(&utc, "%Y-%m-%d %H:%M:%S") {
            let local = time.and_utc().with_timezone(&chrono::Local);
            fields.insert(Field::Taken, local.format("%Y-%m-%d %H:%M:%S").to_string());
        }
    }
    fields
}
