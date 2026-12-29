//! Folders named on the command line, which is how the Shell hands a folder to the
//! program registered for its `open` verb. A file stands for its folder. Switches and
//! Shell namespace names (`::{CLSID}`, `shell:`) name no folder Oxyde lists and are
//! left out, as a location that does not exist.
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub(super) fn locations(arguments: impl Iterator<Item = OsString>, current: &Path) -> Vec<String> {
    arguments
        .filter_map(|argument| {
            let found = argument
                .to_str()
                .and_then(|argument| location(argument, current));
            if found.is_none() {
                log::warn!("Ignoring startup location {argument:?}");
            }
            found
        })
        .collect()
}

/// The path an argument names, absolute or from `current`, without `.`, `..` or a
/// trailing separator.
fn named(argument: &str, current: &Path) -> Option<PathBuf> {
    // `"C:\"` reaches the program as `C:"`: the backslash escaped the closing quote.
    let argument = argument.trim_end_matches('"');
    if argument.is_empty() || argument.starts_with(['-', '/', ':']) || argument.contains("::{") {
        return None;
    }
    let scheme = argument.split_once(':').map_or("", |(scheme, _)| scheme);
    if scheme.len() > 1 && !argument.starts_with(r"\\") {
        return None;
    }
    // A bare `C:` would name the drive's current folder, not its root.
    let path = if scheme.len() == 1 && argument.len() == 2 {
        current.join(format!(r"{argument}\"))
    } else {
        current.join(argument)
    };
    let path = std::path::absolute(path).ok()?;
    Some(path.components().collect())
}

fn location(argument: &str, current: &Path) -> Option<String> {
    // A server alone is no path to the file system, which would read `\\server` from the
    // current drive: its tab lists its shares, and asks to sign in where needed.
    let server = argument.trim_end_matches('"');
    if crate::commands::io::is_network_server(server) {
        return Some(server.trim_end_matches('\\').to_owned());
    }
    let path = named(argument, current)?;
    // Before the first window: nothing is on screen yet that a slow share could freeze.
    let folder = match std::fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => path.as_path(),
        Ok(_) => path.parent()?,
        Err(error) => match locked_drive(&path, &error) {
            Some(drive) => drive,
            // The tab opened on a share that asks to sign in asks.
            None => return asks_to_sign_in(&path, &error),
        },
    };
    folder.to_str().map(str::to_owned)
}

fn asks_to_sign_in(path: &Path, error: &std::io::Error) -> Option<String> {
    let path = path.to_str()?;
    super::windows_share_login::may_help(path, error.raw_os_error(), std::time::Duration::ZERO)
        .then(|| path.to_owned())
}

/// The drive of a path that could not be read for being locked by BitLocker: the tab opened
/// on it offers to unlock it.
fn locked_drive<'a>(path: &'a Path, error: &std::io::Error) -> Option<&'a Path> {
    (error.raw_os_error() == Some(super::windows_bitlocker::LOCKED_VOLUME))
        .then(|| path.ancestors().last())
        .flatten()
}

/// Existing folders among the locations a later launch sent.
pub(super) fn folders(locations: &[String]) -> Vec<String> {
    locations
        .iter()
        .filter_map(|sent| location(sent, Path::new(r"C:\")))
        .collect()
}

/// Existing files and folders among the items a launcher sent to select, each with the
/// folder it is in.
pub(super) fn items(sent: &[String]) -> Vec<String> {
    sent.iter()
        .filter_map(|sent| {
            let path = named(sent, Path::new(r"C:\"))?;
            path.parent()?;
            std::fs::symlink_metadata(&path).ok()?;
            path.to_str().map(str::to_owned)
        })
        .collect()
}

#[cfg(test)]
#[path = "windows_startup/tests/locations.rs"]
mod tests;
