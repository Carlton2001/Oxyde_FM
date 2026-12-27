//! UDisks2 client: block devices with a filesystem, the drive that holds them, and the
//! calls that unlock, mount, unmount and eject them.
use crate::platform::VeraCryptOptions;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use zbus::blocking::{fdo::ObjectManagerProxy, Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const PARTITION_TABLE: &str = "org.freedesktop.UDisks2.PartitionTable";
const PARTITION: &str = "org.freedesktop.UDisks2.Partition";
pub(super) const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
pub(super) const LOOP: &str = "org.freedesktop.UDisks2.Loop";
pub(super) const SERVICE: &str = "org.freedesktop.UDisks2";

static AVAILABLE: AtomicBool = AtomicBool::new(false);

pub(super) struct Block {
    pub object: String,
    pub device: String,
    /// The device's kernel number, major and minor together.
    pub number: u64,
    pub label: String,
    /// UDisks2 `IdUUID`, empty when the filesystem has none.
    pub uuid: String,
    /// UDisks2 `IdType` and `IdVersion`, such as `vfat` and `FAT32`.
    pub id_type: String,
    pub id_version: String,
    /// `filesystem`, `crypto`, `raid`, `other` or empty.
    pub id_usage: String,
    pub size: u64,
    pub hint_ignore: bool,
    /// A whole disk partitioned: its partitions are the volumes.
    pub partitioned: bool,
    /// `/etc/fstab` mount point and options, when the system configures the filesystem.
    pub fstab: Option<(String, String)>,
    /// `None` without a filesystem; empty when the filesystem is not mounted.
    pub mount_points: Option<Vec<String>>,
    /// The drive to eject with it, which for an unlocked volume is its encrypted block's.
    pub drive: Option<Drive>,
    /// LUKS, BitLocker or VeraCrypt, unlocked or not.
    pub encrypted: bool,
    /// The encrypted block an unlocked volume comes from.
    pub unlocked_from: Option<String>,
    /// The whole disks under an LVM or RAID volume, which has no drive of its own.
    pub disks_below: Vec<String>,
    /// The file a loop device reads, as the kernel resolved it.
    pub loop_backing: Option<String>,
    /// The partitioned block this partition belongs to.
    pub partition_of: Option<String>,
}

#[derive(Clone)]
pub(super) struct Drive {
    pub object: String,
    pub removable: bool,
    pub optical: bool,
    pub usb: bool,
    pub ejectable: bool,
    pub can_power_off: bool,
    /// `Vendor` and `Model` together, as GNOME Disks names the disk.
    pub model: String,
    /// 0 for solid state, the speed or -1 for a rotating disk, as the kernel tells.
    pub rotation_rate: i32,
}

type Properties = HashMap<String, OwnedValue>;

/// Whether the last listing reached UDisks2.
pub(super) fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

fn with_connection<T>(call: impl FnOnce(&Connection) -> zbus::Result<T>) -> zbus::Result<T> {
    static CONNECTION: Mutex<Option<Connection>> = Mutex::new(None);
    let connection = {
        let mut slot = CONNECTION
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match slot.as_ref() {
            Some(connection) => connection.clone(),
            None => slot.insert(Connection::system()?).clone(),
        }
    };
    let result = call(&connection);
    if matches!(&result, Err(error) if !matches!(error, zbus::Error::MethodError(..) | zbus::Error::FDO(_)))
    {
        // Reconnect on the next call, in case the bus connection itself failed.
        *CONNECTION
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }
    result
}

/// Blocking D-Bus call; run on a background worker.
pub(super) fn blocks() -> zbus::Result<Vec<Block>> {
    let objects = with_connection(|connection| {
        ObjectManagerProxy::builder(connection)
            .destination(SERVICE)?
            .path("/org/freedesktop/UDisks2")?
            .build()?
            .get_managed_objects()
            .map_err(zbus::Error::from)
    });
    AVAILABLE.store(objects.is_ok(), Ordering::Relaxed);
    let objects = objects?;

    let interfaces: HashMap<String, HashMap<&str, &Properties>> = objects
        .iter()
        .map(|(path, interfaces)| {
            let interfaces = interfaces
                .iter()
                .map(|(name, properties)| (name.as_str(), properties))
                .collect();
            (path.to_string(), interfaces)
        })
        .collect();
    let drives: HashMap<&str, Drive> = interfaces
        .iter()
        .filter_map(|(path, interfaces)| Some((path.as_str(), drive(path, interfaces.get(DRIVE)?))))
        .collect();
    let mut blocks: Vec<Block> = interfaces
        .iter()
        .filter_map(|(object, interfaces)| {
            let block = interfaces.get(BLOCK)?;
            let drive_path = block
                .get("Drive")
                .and_then(|value| value.downcast_ref::<ObjectPath>().ok());
            Some(Block {
                object: object.clone(),
                device: bytes_string(block.get("PreferredDevice")).unwrap_or_default(),
                number: number(block, "DeviceNumber"),
                label: string(block, "IdLabel"),
                uuid: string(block, "IdUUID"),
                id_type: string(block, "IdType"),
                id_version: string(block, "IdVersion"),
                id_usage: string(block, "IdUsage"),
                size: number(block, "Size"),
                hint_ignore: boolean(block, "HintIgnore"),
                partitioned: interfaces.contains_key(PARTITION_TABLE),
                fstab: fstab(block),
                mount_points: interfaces
                    .get(FILESYSTEM)
                    .map(|filesystem| mount_points(filesystem)),
                drive: drive_path.and_then(|path| drives.get(path.as_str()).cloned()),
                encrypted: interfaces.contains_key(ENCRYPTED),
                unlocked_from: object_path(block, "CryptoBackingDevice"),
                disks_below: Vec::new(),
                loop_backing: interfaces
                    .get(LOOP)
                    .and_then(|properties| bytes_string(properties.get("BackingFile")))
                    .filter(|path| !path.is_empty()),
                partition_of: interfaces
                    .get(PARTITION)
                    .and_then(|properties| object_path(properties, "Table")),
            })
        })
        .collect();
    blocks.sort_by(|a, b| a.device.cmp(&b.device));
    super::layers::resolve(&mut blocks, super::disks::below);
    Ok(blocks)
}

/// Calls `method` with an empty option map, so that polkit may ask for authentication.
pub(super) fn call(object: &str, interface: &str, method: &str) -> zbus::Result<()> {
    with_connection(|connection| {
        let options: HashMap<&str, Value> = HashMap::new();
        Proxy::new(connection, SERVICE, object, interface)?.call_method(method, &(options,))?;
        Ok(())
    })
}

/// `Manager.LoopSetup` on an image opened by the caller, read-only, which returns the new
/// loop device. polkit lets the active session's user do it.
pub(super) fn loop_setup(image: std::os::fd::BorrowedFd<'_>) -> zbus::Result<String> {
    with_connection(|connection| {
        let options: HashMap<&str, Value> = HashMap::from([("read-only", Value::from(true))]);
        let device: zbus::zvariant::OwnedObjectPath = Proxy::new(
            connection,
            SERVICE,
            "/org/freedesktop/UDisks2/Manager",
            "org.freedesktop.UDisks2.Manager",
        )?
        .call("LoopSetup", &(zbus::zvariant::Fd::from(image), options))?;
        Ok(device.to_string())
    })
}

/// `Loop.SetAutoclear`: the kernel then detaches the device once nothing uses it.
pub(super) fn set_autoclear(object: &str) -> zbus::Result<()> {
    with_connection(|connection| {
        let options: HashMap<&str, Value> = HashMap::new();
        Proxy::new(connection, SERVICE, object, LOOP)?
            .call_method("SetAutoclear", &(true, options))?;
        Ok(())
    })
}

/// `Filesystem.Mount`, which returns the mount point UDisks2 chose.
pub(super) fn mount(object: &str) -> zbus::Result<String> {
    with_connection(|connection| {
        let options: HashMap<&str, Value> = HashMap::new();
        Proxy::new(connection, SERVICE, object, FILESYSTEM)?.call("Mount", &(options,))
    })
}

/// `Encrypted.Unlock`, which returns the block of the unlocked volume and heeds `options` for
/// VeraCrypt alone.
pub(super) fn unlock(
    object: &str,
    password: &str,
    options: VeraCryptOptions,
) -> zbus::Result<String> {
    with_connection(|connection| {
        let options = HashMap::from([
            ("pim", Value::from(options.pim)),
            ("hidden", Value::from(options.hidden)),
        ]);
        let unlocked: zbus::zvariant::OwnedObjectPath =
            Proxy::new(connection, SERVICE, object, ENCRYPTED)?
                .call("Unlock", &(password, options))?;
        Ok(unlocked.to_string())
    })
}

fn drive(object: &str, properties: &Properties) -> Drive {
    Drive {
        object: object.to_string(),
        removable: boolean(properties, "Removable") || boolean(properties, "MediaRemovable"),
        optical: boolean(properties, "Optical"),
        usb: string(properties, "ConnectionBus") == "usb",
        ejectable: boolean(properties, "Ejectable"),
        can_power_off: boolean(properties, "CanPowerOff"),
        model: [string(properties, "Vendor"), string(properties, "Model")]
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        rotation_rate: properties
            .get("RotationRate")
            .and_then(|value| value.downcast_ref::<i32>().ok())
            .unwrap_or(-1),
    }
}

fn boolean(properties: &Properties, name: &str) -> bool {
    properties
        .get(name)
        .and_then(|value| value.downcast_ref::<bool>().ok())
        .unwrap_or(false)
}

fn number(properties: &Properties, name: &str) -> u64 {
    properties
        .get(name)
        .and_then(|value| value.downcast_ref::<u64>().ok())
        .unwrap_or(0)
}

/// UDisks2 writes `/` for no object.
fn object_path(properties: &Properties, name: &str) -> Option<String> {
    properties
        .get(name)?
        .downcast_ref::<ObjectPath>()
        .ok()
        .map(|path| path.to_string())
        .filter(|path| path != "/")
}

fn string(properties: &Properties, name: &str) -> String {
    properties
        .get(name)
        .and_then(|value| value.downcast_ref::<&str>().ok().map(str::to_owned))
        .unwrap_or_default()
}

/// UDisks2 sends paths as NUL-terminated byte arrays (`ay`).
fn bytes_string(value: Option<&OwnedValue>) -> Option<String> {
    let bytes = Vec::<u8>::try_from(value?.try_clone().ok()?).ok()?;
    Some(String::from_utf8_lossy(bytes.strip_suffix(&[0]).unwrap_or(&bytes)).into_owned())
}

/// `Configuration` is `a(sa{sv})`; the `fstab` entry holds `dir` and `opts` as byte strings.
fn fstab(block: &Properties) -> Option<(String, String)> {
    let entries = Vec::<(String, HashMap<String, OwnedValue>)>::try_from(
        block.get("Configuration")?.try_clone().ok()?,
    )
    .ok()?;
    let (_, entry) = entries.into_iter().find(|(kind, _)| kind == "fstab")?;
    Some((
        bytes_string(entry.get("dir"))?,
        bytes_string(entry.get("opts")).unwrap_or_default(),
    ))
}

fn mount_points(filesystem: &Properties) -> Vec<String> {
    filesystem
        .get("MountPoints")
        .and_then(|value| Vec::<Vec<u8>>::try_from(value.try_clone().ok()?).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|bytes| {
            String::from_utf8_lossy(bytes.strip_suffix(&[0]).unwrap_or(&bytes)).into_owned()
        })
        .collect()
}
