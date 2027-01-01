//! Whether the way to a folder is the system's alone.
use super::super::super::linux_volumes::unescape_bytes;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The real path of `folder`, once neither it nor any of its parents can be changed by the
/// user: nobody but an administrator can then put another folder or a link in its place.
pub(super) fn resolved(folder: &Path) -> io::Result<PathBuf> {
    let resolved = std::fs::canonicalize(folder)?;
    let mounts = std::fs::read("/proc/self/mountinfo")?;
    let configured = match std::fs::read("/etc/fstab") {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        // Who may unmount what it names is then unknown.
        configured => configured?,
    };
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
/// program of the user serves. Names are compared by their bytes, as they need not be UTF-8,
/// and a mount that cannot be read counts as one.
fn on_the_user_mount(folder: &Path, mounts: &[u8], configured: &[u8]) -> bool {
    let below = |point: &[u8]| folder.starts_with(OsStr::from_bytes(&unescape_bytes(point)));
    if ["/run/media", "/media"]
        .iter()
        .any(|place| folder.starts_with(place))
    {
        return true;
    }
    let options =
        |field: &[u8], wanted: fn(&[u8]) -> bool| field.split(|byte| *byte == b',').any(wanted);
    let lent = configured.split(|byte| *byte == b'\n').any(|line| {
        let mut fields = line
            .split(u8::is_ascii_whitespace)
            .filter(|field| !field.is_empty());
        let comment = fields.next().is_none_or(|source| source.starts_with(b"#"));
        let point = fields.next().unwrap_or_default();
        // `x-systemd.automount,user` and the like: any of its options.
        let anyone = fields.nth(1).is_some_and(|field| {
            options(field, |option| {
                matches!(option, b"user" | b"users" | b"owner" | b"group")
            })
        });
        !comment && anyone && point.starts_with(b"/") && below(point)
    });
    // `id parent dev root point options [optional...] - type source super_options`
    let mut lines = mounts
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    lent || lines.any(|line| {
        let mut fields = line.split(|byte| *byte == b' ');
        let point = fields.nth(4);
        let mut filesystem = fields.skip_while(|field| *field != b"-").skip(1);
        let (Some(point), Some(_)) = (point, filesystem.next()) else {
            return true;
        };
        let served =
            |option: &[u8]| (option.strip_prefix(b"user_id=")).is_some_and(|id| id != b"0");
        below(point) && filesystem.any(|field| options(field, served))
    })
}

#[cfg(test)]
#[path = "tests/parents.rs"]
mod tests;
