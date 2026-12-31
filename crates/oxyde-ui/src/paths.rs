//! Paths compared as the platform treats them, and the location above each.

use oxyde_core::utils::portable_path;
use oxyde_platform_api::models::DriveInfo;
use std::borrow::Cow;
use std::path::Path;
#[cfg(target_os = "windows")]
use std::path::PathBuf;

/// The form two spellings of one path share. Windows ignores separators, the
/// extended-length prefix, trailing separators and case, except inside a WSL
/// distribution, whose Linux names keep their case; elsewhere paths compare by
/// component, so only a trailing separator differs.
pub(crate) fn comparable(path: &Path) -> Cow<'_, Path> {
    #[cfg(target_os = "windows")]
    {
        let mut text = path.to_string_lossy().replace('/', "\\");
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            text = format!(r"\\{rest}");
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            text = rest.to_string();
        }
        let text = text.trim_end_matches('\\');
        if let Some(rest) = crate::platform::wsl_relative(text) {
            // Both names of the root, and the distribution's name, ignore case.
            let rest = rest.trim_start_matches('\\');
            let (distribution, inner) = rest.split_once('\\').unwrap_or((rest, ""));
            return Cow::Owned(PathBuf::from(
                format!(
                    r"{}\{}\{inner}",
                    crate::platform::WSL_ROOT,
                    distribution.to_lowercase()
                )
                .trim_end_matches('\\'),
            ));
        }
        Cow::Owned(PathBuf::from(text.to_lowercase()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Cow::Borrowed(path)
    }
}

/// Whether two paths name the same place.
pub(crate) fn paths_match(left: &str, right: &str) -> bool {
    left == right || comparable(Path::new(left)) == comparable(Path::new(right))
}

/// Whether `path` is `root` or lies under it, by whole components: `folder-other`
/// is not under `folder`.
pub(crate) fn path_within(path: &Path, root: &Path) -> bool {
    comparable(path).starts_with(comparable(root))
}

/// Where Up leads from `path`: a bare server to the network neighborhood, a share's
/// root to its server, anything else to its parent folder. None at a root. `drives`
/// gives the shares GVfs mounted, whose root is a local folder named after no server.
pub(crate) fn parent_location(path: &str, drives: &[DriveInfo]) -> Option<String> {
    if oxyde_archive::commands::io::is_network_server(path) {
        return Some(NETWORK_NEIGHBORHOOD.into());
    }
    #[cfg(target_os = "windows")]
    if let Some(server) = share_server(path) {
        return Some(server);
    }
    if let Some(uri) = gvfs_mount_uri(path, drives) {
        return Some(mount_parent(uri));
    }
    // GVfs mounts a phone in a folder of its own, which leads nowhere.
    if drives.iter().any(|drive| {
        drive.drive_type == crate::platform::PORTABLE_DRIVE && paths_match(&drive.path, path)
    }) {
        return None;
    }
    let portable = |path: &str| crate::platform::platform().is_portable_path(path);
    // Nothing is above a phone: its scheme alone is no place.
    if portable(path) {
        return portable_path::split(path).map(|(folder, _)| folder);
    }
    Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
}

/// Where Up leads from `path`, as the top bar's button: none from the trash, the
/// network neighborhood or search results, which have no folder above them.
pub(crate) fn up_location(path: &str, drives: &[DriveInfo]) -> Option<String> {
    let special = path == "trash://"
        || path.starts_with("trash:\\\\")
        || path == NETWORK_NEIGHBORHOOD
        || path.starts_with("search://");
    if special {
        None
    } else {
        parent_location(path, drives)
    }
}

/// The network neighbourhood, a server's list of shares or a phone's list of storages:
/// places to open, where nothing is created, pasted, moved, renamed or removed.
pub(crate) fn is_network_listing(path: &str) -> bool {
    path == NETWORK_NEIGHBORHOOD
        || oxyde_archive::commands::io::is_network_server(path)
        || (crate::platform::platform().is_portable_path(path)
            && portable_path::split(path).is_none())
}

/// A place no file operation reads or writes: the network neighbourhood, a server, a
/// network device, or a share reached by URI only (Linux, GVfs's FUSE missing). What a
/// phone's storages hold is copied and written by its own protocol.
pub(crate) fn is_network_place(path: &str) -> bool {
    let platform = crate::platform::platform();
    is_network_listing(path)
        || path.starts_with("::{")
        || (platform.is_remote_uri(path) && !platform.is_portable_path(path))
}

/// The path of `name` in `folder`, written as listings write it.
pub(crate) fn child_path(folder: &str, name: &str) -> String {
    if crate::platform::platform().is_portable_path(folder) {
        return portable_path::child(folder, name);
    }
    Path::new(folder).join(name).to_string_lossy().into_owned()
}

/// The entry that stands for `previous` in `parent` when Up led there from the root of
/// a share GVfs mounted: its server lists the share by URI, not by its local folder.
pub(crate) fn share_left_for_server(
    parent: &str,
    previous: &str,
    drives: &[DriveInfo],
) -> Option<String> {
    let uri = gvfs_mount_uri(previous, drives)?;
    (mount_parent(uri) == parent).then(|| uri.trim_end_matches('/').to_owned())
}

/// The URI of the GVfs mount whose root is `path`.
fn gvfs_mount_uri<'a>(path: &str, drives: &'a [DriveInfo]) -> Option<&'a str> {
    drives
        .iter()
        .find(|drive| drive.drive_type == "remote" && paths_match(&drive.path, path))
        .and_then(|drive| drive.remote_path.as_deref())
        .filter(|uri| uri.contains("://"))
}

const NETWORK_NEIGHBORHOOD: &str = "__network_vincinity__";

/// Above a GVfs mount of `uri`: an SMB share's server, which lists its shares, else
/// the network neighborhood, as the mount is the server itself or a folder in it.
fn mount_parent(uri: &str) -> String {
    let server = uri
        .split_once("://")
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("smb"))
        .and_then(|(_, rest)| rest.trim_end_matches('/').split_once('/'))
        .filter(|(server, share)| !server.is_empty() && !share.is_empty() && !share.contains('/'));
    match server {
        Some((server, _)) => format!("smb://{server}/"),
        None => NETWORK_NEIGHBORHOOD.into(),
    }
}

/// The server of `\\server\share`, plain or verbatim, which the path API sees as a
/// root. A WSL distribution is no share of a listable server.
#[cfg(target_os = "windows")]
fn share_server(path: &str) -> Option<String> {
    let tail = path
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| path.strip_prefix(r"\\"))?;
    let (server, share) = tail.split_once('\\')?;
    let share = share.trim_end_matches('\\');
    let valid = !server.is_empty()
        && !matches!(server, "?" | ".")
        && !share.is_empty()
        && !share.contains('\\');
    (valid && !crate::platform::is_wsl_path(path)).then(|| format!(r"\\{server}"))
}

#[cfg(test)]
#[path = "paths/tests/matching.rs"]
mod tests;

#[cfg(test)]
#[path = "paths/tests/parent.rs"]
mod parent_tests;
