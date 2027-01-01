//! Mount table snapshot for drag defaults: refreshed in the background, read while rendering.
use std::sync::{Arc, RwLock};

static MOUNT_POINTS: RwLock<Option<Arc<[String]>>> = RwLock::new(None);

pub(crate) fn replace_mount_points(points: Vec<String>) {
    if let Ok(mut current) = MOUNT_POINTS.write() {
        if current.as_deref() != Some(points.as_slice()) {
            *current = Some(points.into());
        }
    }
}

/// The mount points at one time, which another survey replaces only once they changed.
pub(super) struct MountPoints(Option<Arc<[String]>>);

impl MountPoints {
    pub(super) fn now() -> Self {
        Self(snapshot())
    }
}

impl PartialEq for MountPoints {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(left), Some(right)) => Arc::ptr_eq(left, right),
            (left, right) => left.is_none() && right.is_none(),
        }
    }
}

fn snapshot() -> Option<Arc<[String]>> {
    MOUNT_POINTS.read().ok().and_then(|points| points.clone())
}

/// Deepest mount point containing `path`, compared lexically: symbolic links are not resolved.
fn mount_of<'a>(points: &'a [String], path: &str) -> Option<&'a str> {
    points
        .iter()
        .filter(|point| contains(point, path))
        .max_by_key(|point| point.trim_end_matches(['/', '\\']).len())
        .map(String::as_str)
}

/// Whole components, with the platform's rules (case and prefixes on Windows).
#[cfg(target_os = "windows")]
fn contains(point: &str, path: &str) -> bool {
    crate::paths::path_within(std::path::Path::new(path), std::path::Path::new(point))
}

#[cfg(not(target_os = "windows"))]
fn contains(point: &str, path: &str) -> bool {
    let point = point.trim_end_matches('/');
    path == point
        || path
            .strip_prefix(point)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Drive letter or share of each path, whatever its spelling (`\\?\`, case, `/`), or
/// storage of a phone.
#[cfg(target_os = "windows")]
pub(super) fn roots_differ(src: &str, dst: &str) -> bool {
    use oxyde_core::utils::{path_text::without_verbatim_prefix, portable_path};
    if let (Some(src), Some(dst)) = (portable_path::segments(src), portable_path::segments(dst)) {
        let storage = |names: &[String]| {
            names
                .iter()
                .take(2)
                .map(|name| name.to_lowercase())
                .collect::<Vec<_>>()
        };
        return storage(&src) != storage(&dst);
    }
    let root = |path: &str| {
        let path = without_verbatim_prefix(&path.replace('/', "\\")).to_lowercase();
        std::path::Path::new(&path)
            .components()
            .next()
            .map(|root| root.as_os_str().to_owned())
    };
    root(src) != root(dst)
}

/// Before the first snapshot, paths are treated as one volume, as `/` roots used to be.
pub(super) fn mounts_differ(src: &str, dst: &str) -> bool {
    snapshot().is_some_and(|points| volumes_differ(&points, src, dst))
}

fn volumes_differ(points: &[String], src: &str, dst: &str) -> bool {
    mount_of(points, src) != mount_of(points, dst)
}

#[cfg(test)]
#[path = "tests/volumes.rs"]
mod tests;
