//! Files of one shot, which share a name: a RAW file, its JPEG, its XMP sidecar.
use std::collections::HashMap;
use std::path::Path;

/// What a file brings to its group; the first kind present leads it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Role {
    Raw,
    Image,
    Video,
    Audio,
    Sidecar,
}

const RAW: &[&str] = &[
    "dng", "nef", "nrw", "cr2", "cr3", "crw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef",
    "srw", "x3f", "3fr", "iiq", "mef", "mos", "erf", "kdc", "dcr", "rwl",
];
const IMAGE: &[&str] = &[
    "jpg", "jpeg", "jpe", "heic", "heif", "hif", "avif", "tif", "tiff", "png", "webp",
];
const VIDEO: &[&str] = &["mov", "mp4", "m4v", "avi", "mts", "m2ts", "3gp"];
const AUDIO: &[&str] = &["wav", "mp3", "m4a", "flac"];
const SIDECAR: &[&str] = &["xmp", "aae", "thm", "pp3", "dop", "srt", "lrv", "lrf"];

fn role(extension: &str) -> Option<Role> {
    let extension = extension.to_ascii_lowercase();
    [
        (RAW, Role::Raw),
        (IMAGE, Role::Image),
        (VIDEO, Role::Video),
        (AUDIO, Role::Audio),
        (SIDECAR, Role::Sidecar),
    ]
    .into_iter()
    .find_map(|(list, role)| list.contains(&extension.as_str()).then_some(role))
}

/// Its common part, what follows it with its dots, and what the file is.
pub(super) fn parts(name: &str) -> Option<(&str, &str, Role)> {
    let (stem, extension) = name.rsplit_once('.')?;
    let role = role(extension)?;
    let mut length = stem.len();
    // `DSC_42.NEF.xmp` goes with `DSC_42.NEF`.
    if role == Role::Sidecar {
        if let Some((inner, media)) = stem.rsplit_once('.') {
            if self::role(media).is_some_and(|role| role != Role::Sidecar) {
                length = inner.len();
            }
        }
    }
    (length > 0).then(|| (&name[..length], &name[length..], role))
}

/// The rows of each group of two files or more, in their order in the list.
pub(super) fn groups<'a>(
    rows: impl IntoIterator<Item = (usize, &'a Path, &'a str)>,
) -> Vec<Vec<usize>> {
    let mut places = HashMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (row, parent, name) in rows {
        let Some((stem, ..)) = parts(name) else {
            continue;
        };
        let place = *places.entry((parent, stem)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[place].push(row);
    }
    groups.retain(|group| group.len() > 1);
    groups
}
