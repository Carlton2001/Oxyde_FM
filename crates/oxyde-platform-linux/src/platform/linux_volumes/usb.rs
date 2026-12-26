//! The USB devices plugged in, as udev describes them: at once, and without asking them.
use crate::platform::linux_gio;
use std::path::{Path, PathBuf};

pub(super) struct UsbDevice {
    vendor: String,
    /// `/dev/bus/usb/001/005`: it goes with the device, and another plug-in changes it.
    pub(super) node: Option<String>,
    /// Its entry in the database of udev.
    record: String,
}

impl UsbDevice {
    pub(super) fn is_from(&self, vendor: &str) -> bool {
        self.vendor.trim_end() == vendor
    }

    pub(super) fn property(&self, name: &str) -> Option<&str> {
        value(&self.record, &format!("E:{name}"))
    }
}

fn value<'a>(record: &'a str, name: &str) -> Option<&'a str> {
    record
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

pub(super) fn plugged() -> Vec<UsbDevice> {
    plugged_in(
        Path::new("/sys/bus/usb/devices"),
        Path::new("/run/udev/data"),
    )
}

pub(super) fn plugged_in(devices: &Path, database: &Path) -> Vec<UsbDevice> {
    let Ok(entries) = std::fs::read_dir(devices) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let read = |name| std::fs::read_to_string(entry.path().join(name)).ok();
            // An interface has no vendor.
            let vendor = read("idVendor")?;
            let record = database.join(format!("c{}", read("dev")?.trim_end()));
            let node = read("uevent")?;
            Some(UsbDevice {
                vendor,
                node: value(&node, "DEVNAME").map(|name| format!("/dev/{name}")),
                record: std::fs::read_to_string(record).ok()?,
            })
        })
        .collect()
}

/// The file that stands for the phone or the camera holding `path`, there only while it is
/// plugged in: GVfs shows its files a little longer.
pub(in super::super) fn node_of(path: &Path) -> Option<PathBuf> {
    node_among(plugged(), &linux_gio::device_uri(path)?)
}

/// GVfs names the host of a device after this property.
fn node_among(plugged: Vec<UsbDevice>, uri: &str) -> Option<PathBuf> {
    let (_, host) = uri.split_once("://")?;
    let device = plugged.into_iter().find(|device| {
        device
            .property("ID_SERIAL")
            .is_some_and(|serial| linux_gio::same_location(serial, host))
    });
    device?.node.map(PathBuf::from)
}

#[cfg(test)]
#[path = "tests/usb.rs"]
pub(super) mod tests;
