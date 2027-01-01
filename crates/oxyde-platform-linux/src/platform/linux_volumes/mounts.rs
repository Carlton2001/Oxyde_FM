//! The kernel mount table: mount points, so a drop can tell when `rename` crosses a
//! mount, and entries for volumes UDisks2 does not manage.

pub(super) struct MountEntry {
    pub point: String,
    pub fs_type: String,
    pub source: String,
    /// The mount or its filesystem refuses writes, as `statvfs` reports `ST_RDONLY`.
    pub read_only: bool,
    /// An XFS filesystem keeps the content of some files on another device, `rtdev`.
    pub real_time_device: bool,
    /// The number of the filesystem, which its Btrfs subvolumes share.
    pub device: u64,
    /// The filesystem compresses what it is given.
    pub compresses: bool,
}

/// Every mount of this process's namespace, in kernel order; empty when unreadable.
pub(super) fn table() -> Vec<MountEntry> {
    // One name that is not UTF-8 does not hide the other mounts.
    std::fs::read("/proc/self/mountinfo")
        .map(|table| entries(&String::from_utf8_lossy(&table)))
        .unwrap_or_default()
}

pub(super) fn mount_points() -> Vec<String> {
    points(&table())
}

/// `id parent dev root point options [optional…] - fs_type source super_options`
fn entries(table: &str) -> Vec<MountEntry> {
    table
        .lines()
        .filter_map(|line| {
            let (mount, filesystem) = line.split_once(" - ")?;
            let mut mount = mount.split(' ').skip(2);
            let mut filesystem = filesystem.split(' ');
            let (major, minor) = mount.next()?.split_once(':')?;
            let device = rustix::fs::makedev(major.parse().ok()?, minor.parse().ok()?);
            mount.next()?;
            let point = unescape(mount.next()?);
            let options = mount.next()?;
            let fs_type = unescape(filesystem.next()?);
            let source = unescape(filesystem.next()?);
            let own_options = filesystem.next().unwrap_or("");
            let read_only = [options, own_options]
                .iter()
                .any(|options| options.split(',').any(|option| option == "ro"));
            let real_time_device = own_options
                .split(',')
                .any(|option| option.starts_with("rtdev="));
            let compresses = own_options
                .split(',')
                .any(|option| option.starts_with("compress"));
            Some(MountEntry {
                point,
                fs_type,
                source,
                read_only,
                real_time_device,
                device,
                compresses,
            })
        })
        .filter(|entry| entry.point.starts_with('/'))
        .collect()
}

fn points(entries: &[MountEntry]) -> Vec<String> {
    let mut points: Vec<String> = entries.iter().map(|entry| entry.point.clone()).collect();
    points.sort();
    points.dedup();
    points
}

/// The kernel writes space, tab, newline and backslash as three octal digits.
pub(in crate::platform) fn unescape(field: &str) -> String {
    String::from_utf8_lossy(&unescape_bytes(field.as_bytes())).into_owned()
}

pub(in crate::platform) fn unescape_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let octal = bytes.get(index + 1..index + 4).and_then(|digits| {
            std::str::from_utf8(digits)
                .ok()
                .and_then(|digits| u8::from_str_radix(digits, 8).ok())
        });
        match (bytes[index], octal) {
            (b'\\', Some(byte)) => {
                out.push(byte);
                index += 4;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "tests/mounts.rs"]
mod tests;
