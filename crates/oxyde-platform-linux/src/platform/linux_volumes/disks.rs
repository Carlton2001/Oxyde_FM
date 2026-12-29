//! Physical disks behind paths, which pace copies, scans and searches: the mount table
//! gives a path's device, sysfs its whole disk and whether that disk rotates.
use super::mounts::{self, MountEntry};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const REMOTE: &[&str] = &["nfs", "nfs4", "cifs", "smb3", "smbfs", "fuse.sshfs"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Disk {
    /// 0 when unknown; network shares set the high bit, as on Windows.
    pub id: u64,
    pub ssd: bool,
    /// Every disk behind the filesystem is solid-state and known to be internal.
    pub internal_ssd: bool,
}

/// Callers query every file of a copy or search: one answer per filesystem, kept briefly
/// because the kernel reuses device numbers after a remount.
pub(super) fn disk(path: &Path) -> Disk {
    const FRESH: Duration = Duration::from_secs(10);
    static CACHE: Mutex<Option<HashMap<u64, (Instant, Disk)>>> = Mutex::new(None);
    let Some((existing, device)) = path
        .ancestors()
        .find_map(|path| Some((path, path.metadata().ok()?.dev())))
    else {
        return Disk::default();
    };
    let now = Instant::now();
    if let Some((time, disk)) = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|cache| cache.get(&device))
    {
        if now.duration_since(*time) < FRESH {
            return *disk;
        }
    }
    let path = std::fs::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf());
    let disk = resolve(&path, &mounts::table(), Path::new("/sys"), &|source| {
        let device = std::fs::metadata(source).ok()?.rdev();
        Some((rustix::fs::major(device), rustix::fs::minor(device)))
    });
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    cache.retain(|_, (time, _)| now.duration_since(*time) < FRESH);
    cache.insert(device, (now, disk));
    disk
}

/// Whether the disk holding `folder` is still plugged in: until it is unmounted, the kernel
/// shows what it had read of a disk pulled out.
pub(in crate::platform) fn plugged(folder: &Path) -> bool {
    let Ok(metadata) = folder.metadata() else {
        return false;
    };
    let (major, minor) = (
        rustix::fs::major(metadata.dev()),
        rustix::fs::minor(metadata.dev()),
    );
    let path = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    listed(&path, (major, minor), Path::new("/sys"), &mounts::table())
}

/// Btrfs and shares have a device number of their own: the mount table names what holds them.
fn listed(path: &Path, (major, minor): (u32, u32), sys: &Path, entries: &[MountEntry]) -> bool {
    let block = sys.join("dev/block");
    if major != 0 {
        return !block.exists() || block.join(format!("{major}:{minor}")).exists();
    }
    deepest(path, entries).is_none_or(|entry| !removed(Path::new(&entry.source), sys))
}

/// Whether the device `source` was there and is gone. A name without a node tells nothing:
/// `/dev/root`, or any disk of the machine seen from a container.
fn removed(source: &Path, sys: &Path) -> bool {
    let disks = sys.join("class/block");
    source.parent() == Some(Path::new("/dev"))
        && !source.ends_with("root")
        && !source.exists()
        && disks.exists()
        && source
            .file_name()
            .is_some_and(|name| !disks.join(name).exists())
}

/// The deepest mount holding the path; a later mount on the same point hides earlier ones.
pub(super) fn deepest<'a>(path: &Path, entries: &'a [MountEntry]) -> Option<&'a MountEntry> {
    entries
        .iter()
        .filter(|entry| path.starts_with(&entry.point))
        .max_by_key(|entry| Path::new(&entry.point).components().count())
}

/// `device` gives the major and minor numbers of a `/dev` node.
pub(super) fn resolve(
    path: &Path,
    entries: &[MountEntry],
    sys: &Path,
    device: &dyn Fn(&str) -> Option<(u32, u32)>,
) -> Disk {
    let Some(entry) = deepest(path, entries) else {
        return Disk::default();
    };
    if REMOTE.contains(&entry.fs_type.as_str()) || entry.source.starts_with("//") {
        let host = entry.source.trim_start_matches("//");
        let host = host.split(['/', ':']).next().unwrap_or(host);
        let host = host.rsplit('@').next().unwrap_or(host);
        let mut hasher = DefaultHasher::new();
        host.hash(&mut hasher);
        return Disk {
            id: hasher.finish() | (1 << 63),
            ..Disk::default()
        };
    }
    if !entry.source.starts_with("/dev/") {
        return Disk::default();
    }
    let Some((major, minor)) = device(&entry.source) else {
        return Disk::default();
    };
    let Some(disk) = whole_disk(sys, major, minor) else {
        return Disk::default();
    };
    let id = std::fs::read_to_string(disk.join("dev"))
        .ok()
        .and_then(|dev| {
            let (major, minor) = dev.trim().split_once(':')?;
            Some((major.parse::<u64>().ok()? << 20 | minor.parse::<u64>().ok()?) + 1)
        })
        .unwrap_or(0);
    let ssd = std::fs::read_to_string(disk.join("queue/rotational"))
        .is_ok_and(|rotational| rotational.trim() == "0");
    let internal_ssd = id != 0
        && !has_unnamed_devices(entry)
        && every_disk(sys, major, minor, entry.fs_type == "btrfs").is_some_and(|disks| {
            !disks.is_empty() && disks.iter().all(|disk| is_internal_ssd(sys, disk))
        });
    Disk {
        id,
        ssd,
        internal_ssd,
    }
}

/// Whether the content may also be on devices that neither the mount table nor sysfs lists:
/// F2FS and bcachefs may span several and do not say so.
fn has_unnamed_devices(entry: &MountEntry) -> bool {
    matches!(entry.fs_type.as_str(), "f2fs" | "bcachefs") || entry.real_time_device
}

/// The numbers of the whole disks a block device sits on, itself for a disk; none when one of
/// them is unknown.
pub(super) fn below(number: u64) -> Vec<u64> {
    disks_below(Path::new("/sys"), number).unwrap_or_default()
}

fn disks_below(sys: &Path, number: u64) -> Option<Vec<u64>> {
    let (major, minor) = (rustix::fs::major(number), rustix::fs::minor(number));
    every_disk(sys, major, minor, false)?
        .iter()
        .map(|disk| {
            let device = std::fs::read_to_string(disk.join("dev")).ok()?;
            let (major, minor) = device.trim().split_once(':')?;
            Some(rustix::fs::makedev(
                major.parse().ok()?,
                minor.parse().ok()?,
            ))
        })
        .collect()
}

/// All the disks behind a block device: those under a LUKS, LVM or RAID volume, and the
/// other devices of a Btrfs filesystem, which the mount table does not name.
fn every_disk(sys: &Path, major: u32, minor: u32, btrfs: bool) -> Option<Vec<PathBuf>> {
    let device = std::fs::canonicalize(sys.join(format!("dev/block/{major}:{minor}"))).ok()?;
    let mut devices = vec![device];
    if btrfs {
        let mut members = None;
        for filesystem in std::fs::read_dir(sys.join("fs/btrfs")).ok()?.flatten() {
            // `features` sits beside the filesystems and has no devices.
            let Ok(entries) = std::fs::read_dir(filesystem.path().join("devices")) else {
                continue;
            };
            let paths: Option<Vec<_>> = entries
                .map(|entry| std::fs::canonicalize(entry.ok()?.path()).ok())
                .collect();
            if paths
                .as_ref()
                .is_none_or(|paths| paths.contains(&devices[0]))
            {
                members = paths;
                break;
            }
        }
        devices = members?;
    }
    let mut disks = Vec::new();
    // Stacked volumes are a few levels deep; a longer chain is not understood.
    for _ in 0..64 {
        let Some(device) = devices.pop() else {
            return Some(disks);
        };
        let below: Vec<PathBuf> = match std::fs::read_dir(device.join("slaves")) {
            Ok(slaves) => slaves
                .map(|slave| std::fs::canonicalize(slave.ok()?.path()).ok())
                .collect::<Option<_>>()?,
            Err(_) => Vec::new(),
        };
        if !below.is_empty() {
            devices.extend(below);
        } else if device.join("partition").exists() {
            devices.push(device.parent()?.to_path_buf());
        } else {
            disks.push(device);
        }
    }
    None
}

/// The place of a disk among the devices tells its bus: `…/nvme/nvme0/nvme0n1` for a local
/// NVMe disk, `…/ata1/…/block/sda` for SATA. USB, SD and eMMC, iSCSI, Fibre Channel, NVMe
/// over a network, virtual and loop devices have other paths, and are not known to be internal.
fn is_internal_ssd(sys: &Path, disk: &Path) -> bool {
    let attribute = |path: &Path, name: &str| {
        std::fs::read_to_string(path.join(name)).map(|value| value.trim().to_owned())
    };
    let internal_bus = disk.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        name == "nvme"
            || name.strip_prefix("ata").is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())
            })
    });
    // A Thunderbolt enclosure holds an NVMe disk too: its PCI port says `removable`.
    let removable = disk
        .ancestors()
        .take_while(|path| *path != sys)
        .any(|path| attribute(path, "removable").is_ok_and(|value| value == "removable"));
    internal_bus
        && !removable
        && attribute(disk, "removable").is_ok_and(|value| value == "0")
        && attribute(disk, "queue/rotational").is_ok_and(|value| value == "0")
}

/// The sysfs directory of the disk holding a block device: a partition's parent, and for a
/// device mapper volume (LUKS, LVM), the disk of its first underlying device.
fn whole_disk(sys: &Path, major: u32, minor: u32) -> Option<PathBuf> {
    let mut device = std::fs::canonicalize(sys.join(format!("dev/block/{major}:{minor}"))).ok()?;
    for _ in 0..8 {
        let slave = std::fs::read_dir(device.join("slaves"))
            .ok()
            .and_then(|mut slaves| slaves.find_map(Result::ok));
        match slave {
            Some(slave) => device = std::fs::canonicalize(slave.path()).ok()?,
            None if device.join("partition").exists() => {
                return device.parent().map(Path::to_path_buf)
            }
            None => return Some(device),
        }
    }
    None
}

#[cfg(test)]
#[path = "tests/disks.rs"]
mod tests;
