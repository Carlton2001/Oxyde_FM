//! iPhones and iPads whose photos GVfs does not announce. Its monitor of cameras asks for
//! their storages once, when they are plugged in: one still locked, or that does not trust
//! this computer yet, has none, and would show only once plugged in again, unlocked.
use super::devices::Plugged;
use std::path::Path;

const VENDOR: &str = "05ac";

pub(super) fn plugged() -> Vec<Plugged> {
    plugged_in(
        Path::new("/sys/bus/usb/devices"),
        Path::new("/run/udev/data"),
    )
}

/// The devices GVfs could mount as cameras, by the properties it reads itself in the
/// `database` of udev, under the URI it would give them.
fn plugged_in(devices: &Path, database: &Path) -> Vec<Plugged> {
    let Ok(entries) = std::fs::read_dir(devices) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let device = entry.path();
            // An interface has no vendor.
            let vendor = std::fs::read_to_string(device.join("idVendor")).ok()?;
            if vendor.trim_end() != VENDOR {
                return None;
            }
            let number = std::fs::read_to_string(device.join("dev")).ok()?;
            let node = std::fs::read_to_string(device.join("uevent")).ok()?;
            let record = database.join(format!("c{}", number.trim_end()));
            let record = std::fs::read_to_string(record).ok()?;
            value(&record, "E:ID_GPHOTO2")?;
            let serial = value(&record, "E:ID_SERIAL").filter(|serial| is_host(serial))?;
            let model = value(&record, "E:ID_MODEL")?;
            Some(Plugged {
                name: model.replace('_', " "),
                uri: format!("gphoto2://{serial}/"),
                node: value(&node, "DEVNAME").map(|name| format!("/dev/{name}")),
            })
        })
        .collect()
}

fn value<'a>(record: &'a str, name: &str) -> Option<&'a str> {
    record
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// Whether the URI bears `serial` as it is.
fn is_host(serial: &str) -> bool {
    !serial.is_empty()
        && serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

#[cfg(test)]
#[path = "tests/apple.rs"]
mod tests;
