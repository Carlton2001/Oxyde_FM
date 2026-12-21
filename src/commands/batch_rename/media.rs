//! Fields read from the content of files. The caller reads them, in an isolated worker.
use super::Field;
use std::collections::BTreeMap;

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
