//! Phones and cameras plugged in, as Nautilus lists them: the volume monitors of GVfs
//! announce them, and a mounted one is a folder of its FUSE mount, where any program reads
//! and writes the files.
use crate::models::DriveInfo;
use crate::platform::linux_gio::{self, RemoteMount};
use crate::platform::{UnmountedVolume, VolumeError, PORTABLE_DRIVE};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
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

/// The devices GVfs mounted, for Oxyde or for the desktop, that share something: a phone
/// left on charging is mounted empty, and comes back once it is told to share its files.
pub(super) fn mounted() -> Vec<DriveInfo> {
    // A phone busy with a transfer answers late: each is asked until it answers once.
    static SHARING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let mounts = linux_gio::device_mounts();
    let mut slot = SHARING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let sharing = slot.get_or_insert_default();
    sharing.retain(|path| mounts.iter().any(|mount| mount.path == *path));
    if mounts.is_empty() {
        return Vec::new();
    }
    let plugged = plugged();
    mounts
        .into_iter()
        .filter(|mount| {
            if sharing.contains(&mount.path) {
                return true;
            }
            match linux_gio::children_within(&mount.uri, ANSWER) {
                Ok(storages) if storages.is_empty() => false,
                Ok(_) => sharing.insert(mount.path.clone()),
                Err(_) => true,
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

/// The devices plugged in that GVfs has not mounted.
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

/// Mounts the device and returns its folder. A phone that shares nothing stays mounted,
/// hidden, as the desktop itself would leave it.
pub(super) fn mount(uri: &str) -> Result<String, VolumeError> {
    let path = linux_gio::mount_device(uri)?;
    if linux_gio::children(uri).is_ok_and(|storages| storages.is_empty()) {
        return Err(VolumeError::SharesNothing);
    }
    Ok(path.to_string_lossy().into_owned())
}

#[derive(Debug, PartialEq, Eq)]
struct Plugged {
    name: String,
    uri: String,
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
/// identifier, name, icon, symbolic icon, UUID, URI to mount and whether it can be mounted.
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
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/devices.rs"]
mod tests;
