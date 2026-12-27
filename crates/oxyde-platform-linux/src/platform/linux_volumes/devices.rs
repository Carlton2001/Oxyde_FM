//! Phones and cameras plugged in, as Nautilus lists them: the volume monitors of GVfs
//! announce them, and a mounted one is a folder of its FUSE mount, where any program reads
//! and writes the files.
use super::{apple, kiod};
use crate::models::DriveInfo;
use crate::platform::linux_gio::{self, Access, RemoteMount, UNATTENDED};
use crate::platform::{RemoteError, UnmountedVolume, VolumeError, WriteProtection, PORTABLE_DRIVE};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{Structure, Value};

/// MTP, PTP, then Apple's own protocol. GIO asks them the same way.
const MONITORS: [&str; 3] = [
    "org.gtk.vfs.MTPVolumeMonitor",
    CAMERAS,
    "org.gtk.vfs.AfcVolumeMonitor",
];
const CAMERAS: &str = "org.gtk.vfs.GPhoto2VolumeMonitor";
pub(super) const MONITOR: &str = "org.gtk.Private.RemoteVolumeMonitor";
const PATH: &str = "/org/gtk/Private/RemoteVolumeMonitor";
/// A survey of the drives waits no longer for a monitor, nor for a phone.
const ANSWER: Duration = Duration::from_secs(3);

/// What each device mounted was found to share. A phone busy with a transfer answers late:
/// it is asked until it answers once.
static SHARING: Mutex<Option<HashMap<PathBuf, Sharing>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sharing {
    Nothing,
    Files(Access),
}

impl Sharing {
    fn of(uri: &str, limit: Duration) -> Result<Self, RemoteError> {
        if linux_gio::children_within(uri, limit)?.is_empty() {
            return Ok(Self::Nothing);
        }
        // Only a camera answers for all its files: the root of a phone takes none itself.
        let access = is_camera(uri).then(|| linux_gio::access(uri, limit));
        Ok(Self::Files(access.flatten().unwrap_or(Access {
            write: true,
            delete: true,
        })))
    }
}

fn is_camera(uri: &str) -> bool {
    uri.starts_with("gphoto2://")
}

fn sharing<T>(read: impl FnOnce(&mut HashMap<PathBuf, Sharing>) -> T) -> T {
    let mut sharing = SHARING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    read(sharing.get_or_insert_default())
}

/// The devices GVfs mounted, for Oxyde or for the desktop, that share something: a phone
/// left on charging is mounted empty, and stays among `unmounted` until it shares its files.
pub(super) fn mounted() -> Vec<DriveInfo> {
    let mounts = linux_gio::device_mounts();
    sharing(|sharing| sharing.retain(|path, _| mounts.iter().any(|mount| mount.path == *path)));
    apple::forget_except(|path| mounts.iter().any(|mount| mount.path == path));
    if mounts.is_empty() {
        return Vec::new();
    }
    let plugged = plugged();
    mounts
        .into_iter()
        .filter(|mount| {
            let known = sharing(|sharing| sharing.get(&mount.path).copied());
            if matches!(known, Some(Sharing::Files(_))) {
                return true;
            }
            match Sharing::of(&mount.uri, ANSWER) {
                Ok(found) => {
                    sharing(|sharing| sharing.insert(mount.path.clone(), found));
                    if found != Sharing::Nothing {
                        apple::learn(&mount.path);
                    }
                    found != Sharing::Nothing
                }
                Err(_) => known != Some(Sharing::Nothing),
            }
        })
        .map(|mount| as_drive(mount, &plugged))
        .collect()
}

/// The mount is named after its protocol, `mtp`: the monitor knows the name of the device.
fn as_drive(mount: RemoteMount, plugged: &[Plugged]) -> DriveInfo {
    let device = plugged
        .iter()
        .find(|device| linux_gio::same_location(&device.uri, &mount.uri));
    DriveInfo {
        path: mount.path.to_string_lossy().into_owned(),
        label: device.map_or(mount.name, |device| device.name.clone()),
        drive_type: PORTABLE_DRIVE.into(),
        total_bytes: 0,
        free_bytes: 0,
        media_type: None,
        physical_id: None,
        remote_path: Some(mount.uri),
        file_system: None,
        volume_bytes: 0,
        volume_id: None,
        device: None,
        disk_model: None,
        locked: false,
    }
}

/// The devices plugged in that GVfs has not mounted, or found to share nothing.
pub(super) fn unmounted() -> Vec<UnmountedVolume> {
    let plugged = plugged();
    if plugged.is_empty() {
        return Vec::new();
    }
    let mounts = linux_gio::device_mounts();
    plugged
        .into_iter()
        .filter(|device| {
            !mounts
                .iter()
                .filter(|mount| !found_empty(&mount.path))
                .any(|mount| linux_gio::same_location(&mount.uri, &device.uri))
        })
        .map(|device| UnmountedVolume {
            id: device.uri,
            label: device.name,
            portable: true,
            locked: false,
            size: 0,
            removable: true,
            file_system: None,
            volume_id: None,
            device: None,
            disk_model: None,
            media_type: None,
            physical_id: None,
        })
        .collect()
}

fn found_empty(path: &Path) -> bool {
    sharing(|sharing| sharing.get(path) == Some(&Sharing::Nothing))
}

/// Adds the cameras that take no file, among those `mounted` just found.
pub(super) fn protect(protection: &mut WriteProtection) {
    let mut cameras: Vec<(PathBuf, Access)> = sharing(|sharing| {
        let found = sharing.iter().filter_map(|(path, found)| match found {
            Sharing::Files(access) if !access.write => Some((path.clone(), *access)),
            _ => None,
        });
        found.collect()
    });
    // The interface compares the answer with the previous one.
    cameras.sort_by(|(left, _), (right, _)| left.cmp(right));
    for (path, access) in cameras {
        let path = path.to_string_lossy().into_owned();
        if access.delete {
            protection.deletable.push(path.clone());
        }
        protection.mounts.push((path, true));
    }
}

/// Whether `id` is that of a device listed by `unmounted`, not an object of UDisks2.
pub(super) fn is_device(id: &str) -> bool {
    id.contains("://")
}

/// Mounts the device and returns its folder. A phone that shares nothing stays mounted, as
/// the desktop itself would leave it, and shown as if it was not.
pub(super) fn mount(uri: &str) -> Result<String, VolumeError> {
    // GVfs reads the storages of a camera once, when it mounts it: an iPhone unlocked since
    // would stay empty.
    let empty = linux_gio::device_mounts().into_iter().find(|mount| {
        is_camera(uri) && linux_gio::same_location(&mount.uri, uri) && found_empty(&mount.path)
    });
    if let Some(mount) = empty {
        linux_gio::unmount(&mount.path)?;
    }
    let path = match linux_gio::mount_device(uri) {
        Err(error @ VolumeError::Other(_)) => mount_held(uri, error)?,
        mounted => mounted?,
    };
    if let Ok(found) = Sharing::of(uri, UNATTENDED) {
        sharing(|sharing| sharing.insert(path.clone(), found));
        if found == Sharing::Nothing {
            return Err(VolumeError::SharesNothing);
        }
        apple::learn(&path);
    }
    Ok(path.to_string_lossy().into_owned())
}

/// Mounts the device that held `path`, plugged in again since. GVfs gives its files the same
/// paths.
pub(in super::super) fn mount_again(path: &Path) -> bool {
    let Some(uri) = linux_gio::device_uri(path) else {
        return false;
    };
    let device = plugged()
        .into_iter()
        .find(|device| linux_gio::same_location(&device.uri, &uri));
    let Some(device) = device else {
        return false;
    };
    mount(&device.uri)
        .inspect_err(|error| log::warn!("{uri} not mounted again: {error:?}"))
        .is_ok()
}

/// MTP and PTP serve one program at a time, and GVfs only says that the device did not
/// open. A phone that KDE keeps for nobody is taken back; otherwise, the programs that have
/// the device open are the error.
fn mount_held(uri: &str, error: VolumeError) -> Result<PathBuf, VolumeError> {
    let node = plugged()
        .into_iter()
        .find(|device| linux_gio::same_location(&device.uri, uri))
        .and_then(|device| device.node);
    let Some(node) = node else {
        return Err(error);
    };
    let mut holders = holders_of(&node);
    if let Some(daemon) = kiod::among(&holders).cloned() {
        let users = kiod::users();
        if !users.is_empty() {
            holders.retain(|name| *name != daemon);
            holders.extend(users);
        } else if connection().is_ok_and(|connection| kiod::quit(&connection, &daemon))
            && lets_go(&daemon, &node)
        {
            return linux_gio::mount_device(uri);
        }
    }
    if holders.is_empty() {
        return Err(error);
    }
    Err(VolumeError::Busy(holders))
}

fn lets_go(daemon: &String, node: &str) -> bool {
    let deadline = Instant::now() + ANSWER;
    while holders_of(node).contains(daemon) {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// GVfs itself is left out: the attempt that just failed can keep the device open.
fn holders_of(node: &str) -> Vec<String> {
    let mut holders = super::holders::holders(&[node.to_string()]);
    holders.retain(|name| !name.starts_with("gvfs"));
    holders
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plugged {
    pub name: String,
    pub uri: String,
    /// `/dev/bus/usb/001/005`, which Apple's own protocol does not have here.
    pub node: Option<String>,
}

fn plugged() -> Vec<Plugged> {
    let Ok(connection) = connection() else {
        return Vec::new();
    };
    MONITORS
        .iter()
        .flat_map(|monitor| {
            // The bus starts a monitor at its first call; one not installed has no phone.
            let reply = connection.call_method(Some(*monitor), PATH, Some(MONITOR), "List", &());
            match reply {
                Ok(reply) => {
                    let mut devices = reply
                        .body()
                        .deserialize::<Structure>()
                        .map(|lists| volumes(&lists))
                        .unwrap_or_default();
                    if *monitor == CAMERAS {
                        add_missing(&mut devices, apple::plugged());
                    }
                    devices
                }
                Err(error) => {
                    log::debug!("{monitor} lists nothing: {error}");
                    Vec::new()
                }
            }
        })
        .collect()
}

fn add_missing(devices: &mut Vec<Plugged>, phones: Vec<Plugged>) {
    for phone in phones {
        let listed = |device: &Plugged| linux_gio::same_location(&device.uri, &phone.uri);
        if !devices.iter().any(listed) {
            devices.push(phone);
        }
    }
}

fn connection() -> zbus::Result<Connection> {
    static CONNECTION: Mutex<Option<Connection>> = Mutex::new(None);
    let mut slot = CONNECTION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(connection) = slot.as_ref() {
        return Ok(connection.clone());
    }
    let connection = zbus::blocking::connection::Builder::session()?
        .method_timeout(ANSWER)
        .build()?;
    Ok(slot.insert(connection).clone())
}

/// The volumes of a monitor's answer, `(drives, volumes, mounts)`. A volume starts with its
/// identifier, name, icon, symbolic icon, UUID, URI to mount and whether it can be mounted;
/// what names it elsewhere, such as its device file, comes eleventh.
fn volumes(lists: &Structure) -> Vec<Plugged> {
    let Some(Value::Array(volumes)) = lists.fields().get(1) else {
        return Vec::new();
    };
    volumes
        .iter()
        .filter_map(|volume| {
            let Value::Structure(volume) = volume else {
                return None;
            };
            let [_, Value::Str(name), _, _, _, Value::Str(uri), Value::Bool(true), ..] =
                volume.fields()
            else {
                return None;
            };
            is_device(uri).then(|| Plugged {
                name: name.to_string(),
                uri: uri.to_string(),
                node: volume.fields().get(10).and_then(device_file),
            })
        })
        .collect()
}

fn device_file(identifiers: &Value) -> Option<String> {
    let Value::Dict(identifiers) = identifiers else {
        return None;
    };
    identifiers.iter().find_map(|(kind, name)| {
        let (Value::Str(kind), Value::Str(name)) = (kind, name) else {
            return None;
        };
        (kind.as_str() == "unix-device").then(|| name.to_string())
    })
}

#[cfg(test)]
#[path = "tests/devices.rs"]
mod tests;
