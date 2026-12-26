//! iPhones and iPads whose photos GVfs does not announce. Its monitor of cameras asks for
//! their storages once, when they are plugged in: one still locked, or that does not trust
//! this computer yet, has none, and would show only once plugged in again, unlocked.
use super::devices::Plugged;
use super::usb::{self, UsbDevice};
use crate::platform::linux_gio;
use crate::utils::device_media;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const VENDOR: &str = "05ac";

/// The devices GVfs could mount as cameras, by the properties it reads itself, under the URI
/// it would give them.
pub(super) fn plugged() -> Vec<Plugged> {
    cameras(usb::plugged())
}

fn cameras(plugged: Vec<UsbDevice>) -> Vec<Plugged> {
    plugged
        .into_iter()
        .filter(|device| device.is_from(VENDOR))
        .filter_map(|device| {
            device.property("ID_GPHOTO2")?;
            let serial = device.property("ID_SERIAL").filter(|name| is_host(name))?;
            Some(Plugged {
                name: device.property("ID_MODEL")?.replace('_', " "),
                uri: format!("gphoto2://{serial}/"),
                node: device.node,
            })
        })
        .collect()
}

/// Whether the URI bears `serial` as it is.
fn is_host(serial: &str) -> bool {
    !serial.is_empty()
        && serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

/// Whether each iPhone mounted gives its originals, once its photos told it. Its setting only
/// changes that when it is plugged in again, hence mounted anew.
static ORIGINALS: Mutex<Option<HashMap<PathBuf, bool>>> = Mutex::new(None);

fn originals<T>(read: impl FnOnce(&mut HashMap<PathBuf, bool>) -> T) -> T {
    let mut originals = ORIGINALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    read(originals.get_or_insert_default())
}

pub(in super::super) fn gives_originals(phone: &Path) -> bool {
    originals(|originals| originals.get(phone).copied().unwrap_or_default())
}

pub(super) fn forget_except(mounted: impl Fn(&Path) -> bool) {
    originals(|originals| originals.retain(|phone, _| mounted(phone)));
}

/// Looks, without waiting for it, for what the photos of the device mounted at `phone` tell.
pub(super) fn learn(phone: &Path) {
    let known = |originals: &mut HashMap<PathBuf, bool>| originals.contains_key(phone);
    if linux_gio::iphone_photos(phone).is_none() || originals(known) {
        return;
    }
    let phone = phone.to_path_buf();
    std::thread::spawn(move || {
        let found = keeps_originals(&phone);
        log::debug!("{} gives its originals: {found}", phone.display());
        // Unplugged meanwhile, it may come back set otherwise.
        if phone.is_dir() {
            originals(|originals| originals.insert(phone, found));
        }
    });
}

/// From the latest photos, in the folder of each month: `202612__`.
fn keeps_originals(phone: &Path) -> bool {
    let names = |folder: &Path| -> Vec<String> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let name = |entry: std::fs::DirEntry| entry.file_name().to_string_lossy().into_owned();
        entries.map(name).collect()
    };
    let mut months = names(phone);
    months.sort_unstable_by(|left, right| right.cmp(left));
    device_media::gives_originals(months.iter().map(|month| names(&phone.join(month))))
}

#[cfg(test)]
#[path = "tests/apple.rs"]
mod tests;
