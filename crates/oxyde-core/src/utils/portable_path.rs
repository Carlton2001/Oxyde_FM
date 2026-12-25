//! Paths of portable devices: `mtp://<device>/<storage>/<folder>`, with `/` alone between
//! names and no escape, so that they read as the device shows them.

const SCHEME: &str = "mtp://";

/// The names along `path`, the device first; none for `mtp://` alone or another scheme.
pub fn segments(path: &str) -> Option<Vec<String>> {
    let scheme = path.get(..SCHEME.len())?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let segments: Vec<String> = path[SCHEME.len()..]
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect();
    (!segments.is_empty()).then_some(segments)
}

/// A name as a path holds it: a separator in it would read as a folder.
pub fn segment(name: &str) -> String {
    name.replace('/', "\u{2215}").replace('\\', "\u{29f5}")
}

pub fn root(device: &str) -> String {
    format!("{SCHEME}{}", segment(device))
}

pub fn child(folder: &str, name: &str) -> String {
    format!("{}/{}", folder.trim_end_matches(['/', '\\']), segment(name))
}

pub fn folder(device: &str, folders: &[String]) -> String {
    folders
        .iter()
        .fold(root(device), |path, name| child(&path, name))
}

/// The folder holding `path`, and its name there; none for a device itself.
pub fn split(path: &str) -> Option<(String, String)> {
    let segments = segments(path)?;
    let (name, above) = segments.split_last()?;
    let (device, folders) = above.split_first()?;
    Some((folder(device, folders), name.clone()))
}

/// `path` as `root` and `child` write it, whatever separators it was given with.
pub fn normalized(path: &str) -> Option<String> {
    let segments = segments(path)?;
    let (device, folders) = segments.split_first()?;
    Some(folder(device, folders))
}

/// Whether `name` is the one a path writes `segment`, whatever its case, as Android's
/// shared storage and the other Windows paths.
pub fn same(name: &str, segment: &str) -> bool {
    let name = self::segment(name);
    name == segment || name.to_lowercase() == segment.to_lowercase()
}

/// Whether both paths lead to one place.
pub fn same_path(left: &str, right: &str) -> bool {
    match (segments(left), segments(right)) {
        (Some(left), Some(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(&right)
                    .all(|(left, right)| same(left, right))
        }
        _ => false,
    }
}

/// Whether `path` is `folder` or lies in it.
pub fn is_within(path: &str, folder: &str) -> bool {
    match (segments(path), segments(folder)) {
        (Some(path), Some(folder)) => {
            path.len() >= folder.len()
                && folder
                    .iter()
                    .zip(&path)
                    .all(|(folder, path)| same(folder, path))
        }
        _ => false,
    }
}

/// The names with a number after those already given: two phones of one model.
pub fn unique<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut given: Vec<String> = Vec::new();
    for name in names {
        let mut candidate = name.to_owned();
        let mut number = 2;
        while given.iter().any(|other| same(other, &segment(&candidate))) {
            candidate = format!("{name} ({number})");
            number += 1;
        }
        given.push(candidate);
    }
    given
}

#[cfg(test)]
#[path = "portable_path/tests/names.rs"]
mod tests;
