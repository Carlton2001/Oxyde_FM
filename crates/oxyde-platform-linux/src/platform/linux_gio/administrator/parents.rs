//! Whether the way to a folder is the system's alone.
use std::io;
use std::path::{Path, PathBuf};

/// The real path of `folder`, once neither it nor any of its parents can be changed by the
/// user: nobody but an administrator can then put another folder or a link in its place.
pub(super) fn resolved(folder: &Path) -> io::Result<PathBuf> {
    let resolved = std::fs::canonicalize(folder)?;
    let mounts = std::fs::read_to_string("/proc/self/mountinfo")?;
    let configured = std::fs::read_to_string("/etc/fstab").unwrap_or_default();
    if on_the_user_mount(&resolved, &mounts, &configured) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("The user can unmount what holds {}", resolved.display()),
        ));
    }
    for parent in resolved.ancestors() {
        if yields(parent)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("The user can change {}", parent.display()),
            ));
        }
    }
    Ok(resolved)
}

/// Its entries can be changed, or its owner could allow it.
fn yields(folder: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::metadata(folder)?.uid();
    Ok(owner == rustix::process::geteuid().as_raw()
        || rustix::fs::access(folder, rustix::fs::Access::WRITE_OK).is_ok())
}

/// Whether the user can take away a volume `folder` is on, and mount another under the same
/// name: UDisks' removable media, those `/etc/fstab` lets anyone mount, and the filesystems a
/// program of the user serves.
fn on_the_user_mount(folder: &Path, mounts: &str, configured: &str) -> bool {
    use super::super::super::linux_volumes::unescape;
    if ["/run/media", "/media"]
        .iter()
        .any(|place| folder.starts_with(place))
    {
        return true;
    }
    let lent = configured
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .any(|line| {
            let mut fields = line.split_whitespace().skip(1);
            let point = fields.next().map(unescape);
            // `x-systemd.automount,user` and the like: any of its options.
            let options = fields.nth(1).unwrap_or("");
            point.is_some_and(|point| point.starts_with('/') && folder.starts_with(point))
                && options
                    .split(',')
                    .any(|option| matches!(option, "user" | "users" | "owner" | "group"))
        });
    // `id parent dev root point options [optional...] - type source super_options`
    lent || mounts.lines().any(|line| {
        let Some((mount, filesystem)) = line.split_once(" - ") else {
            return false;
        };
        mount
            .split(' ')
            .nth(4)
            .is_some_and(|point| folder.starts_with(unescape(point)))
            && filesystem
                .split([' ', ','])
                .any(|option| option.strip_prefix("user_id=").is_some_and(|id| id != "0"))
    })
}

#[cfg(test)]
#[path = "tests/parents.rs"]
mod tests;
