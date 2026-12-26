//! Phones and cameras plugged in, as Nautilus lists them: the volume monitors of GVfs
//! announce them, and a mounted one is a folder of its FUSE mount, where any program reads
//! and writes the files.
use super::kiod;
use crate::models::DriveInfo;
use crate::platform::linux_gio::{self, RemoteMount};
use crate::platform::{UnmountedVolume, VolumeError, PORTABLE_DRIVE};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{Structure, Value};

/// MTP, PTP, then Apple's own protocol. GIO asks them the same way.
const MONITORS: [&str; 3] = [
    "org.gtk.vfs.MTPVolumeMonitor",
    "org.gtk.vfs.GPhoto2VolumeMonitor",
    "org.gtk.vfs.AfcVolumeMonitor",
];
pub(super) const MONITOR: &str = "org.gtk.Private.RemoteVolumeMonitor";
const PATH: &str = "/org/gtk/Private/RemoteVolumeMonitor";
/// A survey of the drives waits no longer for a monitor, nor for a phone.
const ANSWER: Duration = Duration::from_secs(3);

/// Whether each device mounted was found to share something. A phone busy with a transfer
/// answers late: it is asked until it answers once.
static SHARING: Mutex<Option<HashMap<PathBuf, bool>>> = Mutex::new(None);

fn sharing<T>(read: impl FnOnce(&mut HashMap<PathBuf, bool>) -> T) -> T {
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
    if mounts.is_empty() {
        return Vec::new();
    }
    let plugged = plugged();
    mounts
        .into_iter()
        .filter(|mount| {
            if sharing(|sharing| sharing.get(&mount.path) == Some(&true)) {
                return true;
            }
            match linux_gio::children_within(&mount.uri, ANSWER) {
                Ok(storages) => {
                    let shares = !storages.is_empty();
                    sharing(|sharing| sharing.insert(mount.path.clone(), shares));
                    shares
                }
                Err(_) => sharing(|sharing| sharing.get(&mount.path) != Some(&false)),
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
                .filter(|mount| sharing(|sharing| sharing.get(&mount.path) != Some(&false)))
                .any(|mount| linux_gio::same_location(&mount.uri, &device.uri))
        })
        .map(|device| UnmountedVolume {
            id: device.uri,
            label: device.name,
            portable: true,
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

/// Whether `id` is that of a device listed by `unmounted`, not an object of UDisks2.
pub(super) fn is_device(id: &str) -> bool {
    id.contains("://")
}

/// Mounts the device and returns its folder. A phone that shares nothing stays mounted, as
/// the desktop itself would leave it, and shown as if it was not.
pub(super) fn mount(uri: &str) -> Result<String, VolumeError> {
    let path = match linux_gio::mount_device(uri) {
        Err(error @ VolumeError::Other(_)) => mount_held(uri, error)?,
        mounted => mounted?,
    };
    if let Ok(storages) = linux_gio::children(uri) {
        let shares = !storages.is_empty();
        sharing(|sharing| sharing.insert(path.clone(), shares));
        if !shares {
            return Err(VolumeError::SharesNothing);
        }
    }
    Ok(path.to_string_lossy().into_owned())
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
struct Plugged {
    name: String,
    uri: String,
    /// `/dev/bus/usb/001/005`, which an iPhone does not have here.
    node: Option<String>,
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
                Ok(reply) => reply
                    .body()
                    .deserialize::<Structure>()
                    .map(|lists| volumes(&lists))
                    .unwrap_or_default(),
                Err(error) => {
                    log::debug!("{monitor} lists nothing: {error}");
                    Vec::new()
                }
            }
        })
        .collect()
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
