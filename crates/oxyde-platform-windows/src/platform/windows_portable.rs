//! Phones, tablets and cameras plugged in USB, which have no drive letter: Windows reaches
//! them through Windows Portable Devices (WPD), as Explorer does. Oxyde browses them at
//! `mtp://<device>/<storage>/<folder>`, under the names they show.
mod bulk;
mod contents;
mod dates;
mod events;
mod session;
mod worker;

use super::windows_com::{take_string, ComApartment};
use crate::models::{CommandError, DriveInfo, FileEntry};
use crate::platform::{NewPortableFile, PortableSession};
use crate::utils::change_signal::ChangeSignal;
use crate::utils::portable_path;
use session::{Access, Item, Session};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{IPortableDeviceManager, PortableDeviceManager};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// A device plugged in, by its Plug and Play identifier.
struct Device {
    id: String,
    /// Its name in the paths, unlike any other device's.
    name: String,
}

/// USB sticks and cards show as portable devices too, through this enumerator: they have
/// their drive letter.
const VOLUME_ENUMERATOR: &str = "wpdbusenum";

pub(super) fn is_path(path: &str) -> bool {
    portable_path::segments(path).is_some()
}

/// The devices, found without opening any: a phone asleep is not woken.
fn devices() -> Result<Vec<Device>, windows::core::Error> {
    let _com = ComApartment::mta_or_existing()?;
    unsafe {
        let manager: IPortableDeviceManager =
            CoCreateInstance(&PortableDeviceManager, None, CLSCTX_INPROC_SERVER)?;
        let mut count = 0;
        manager.GetDevices(std::ptr::null_mut(), &mut count)?;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut ids = vec![PWSTR::null(); count as usize];
        manager.GetDevices(ids.as_mut_ptr(), &mut count)?;
        let mut found: Vec<(String, String)> = ids
            .into_iter()
            .filter(|id| !id.is_null())
            // Each identifier is freed, those left out included.
            .filter_map(|id| take_string(id).ok())
            .filter(|id| !id.to_lowercase().contains(VOLUME_ENUMERATOR))
            .map(|id| {
                let name = device_name(&manager, &id);
                (id, name)
            })
            .collect();
        // Two devices of one name keep their numbers from one listing to the next.
        found.sort();
        let unique = portable_path::unique(found.iter().map(|(_, name)| name.as_str()));
        Ok(found
            .into_iter()
            .zip(unique)
            .map(|((id, _), name)| Device { id, name })
            .collect())
    }
}

/// The name Explorer shows, else the driver's description.
fn device_name(manager: &IPortableDeviceManager, id: &str) -> String {
    let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    let id = PCWSTR(id.as_ptr());
    let read = |get: &dyn Fn(PWSTR, *mut u32) -> windows::core::Result<()>| {
        let mut length = 0;
        // The first call only gives the length.
        let _ = get(PWSTR::null(), &mut length);
        if length == 0 {
            return None;
        }
        let mut text = vec![0u16; length as usize];
        get(PWSTR(text.as_mut_ptr()), &mut length).ok()?;
        let end = text.iter().position(|unit| *unit == 0);
        let text = String::from_utf16_lossy(&text[..end.unwrap_or(text.len())]);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    read(&|text, length| unsafe { manager.GetDeviceFriendlyName(id, text, length) })
        .or_else(|| read(&|text, length| unsafe { manager.GetDeviceDescription(id, text, length) }))
        .unwrap_or_else(|| "MTP".into())
}

/// Changes of the devices plugged in, or of what they share.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// Wakes the interface, which then lists the devices again.
static SIGNAL: Mutex<Option<Weak<ChangeSignal>>> = Mutex::new(None);
/// What each device plugged in was last found to share, and at which change.
static SHARING: Mutex<Option<HashMap<String, (u64, bool)>>> = Mutex::new(None);
/// A device busy with a transfer may not answer: the list of drives does not wait for it.
const ANSWER: Duration = Duration::from_secs(2);

/// Called from system callbacks, which neither block nor read devices.
pub(super) fn changed() {
    CHANGES.fetch_add(1, Ordering::AcqRel);
}

pub(super) fn wake_with(signal: &Arc<ChangeSignal>) {
    *SIGNAL.lock().unwrap_or_else(|lock| lock.into_inner()) = Some(Arc::downgrade(signal));
}

fn wake() {
    let signal = SIGNAL.lock().unwrap_or_else(|lock| lock.into_inner());
    if let Some(signal) = signal.as_ref().and_then(Weak::upgrade) {
        signal.notify();
    }
}

/// The devices that share files, as the sidebar lists them: a phone that only charges has
/// nothing to show. Their space is unknown until it is asked for.
pub(super) fn drives() -> Vec<DriveInfo> {
    let mut devices = devices().unwrap_or_else(|error| {
        log::warn!("Cannot list portable devices: {error}");
        Vec::new()
    });
    let present: Vec<String> = devices.iter().map(|device| device.id.clone()).collect();
    let mut sharing = SHARING
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .take()
        .unwrap_or_default();
    let known = sharing.len();
    sharing.retain(|id, _| present.contains(id));
    if sharing.len() != known {
        worker::close(move |id| !present.iter().any(|present| present == id));
    }
    devices.retain(|device| shares_files(&device.id, &mut sharing));
    *SHARING.lock().unwrap_or_else(|lock| lock.into_inner()) = Some(sharing);
    devices
        .into_iter()
        .map(|device| DriveInfo {
            path: portable_path::root(&device.name),
            label: device.name,
            drive_type: crate::platform::PORTABLE_DRIVE.into(),
            total_bytes: 0,
            free_bytes: 0,
            media_type: None,
            physical_id: None,
            remote_path: None,
            file_system: None,
            volume_bytes: 0,
            volume_id: None,
            device: None,
            disk_model: None,
        })
        .collect()
}

fn shares_files(id: &str, sharing: &mut HashMap<String, (u64, bool)>) -> bool {
    // Read first: a change during the answer is asked about again.
    let change = CHANGES.load(Ordering::Acquire);
    let known = sharing.get(id).copied();
    if let Some((_, true)) = known.filter(|(at, _)| *at == change) {
        return true;
    }
    match worker::shares_files(id.to_owned(), ANSWER) {
        Some(shares) => {
            sharing.insert(id.to_owned(), (change, shares));
            shares
        }
        None => known.is_some_and(|(_, shares)| shares),
    }
}

/// The identifier of the device of `path`, and the names leading from it to the place.
fn located(path: &str) -> io::Result<(Device, Vec<String>)> {
    let mut names = portable_path::segments(path).ok_or_else(session::missing)?;
    let folders = names.split_off(1);
    let device = devices()
        .map_err(session::failure)?
        .into_iter()
        .find(|device| portable_path::same(&device.name, &names[0]))
        .ok_or_else(session::missing)?;
    Ok((device, folders))
}

/// The entries of a device, of a storage or of a folder. Setting `cancel` gives up.
pub(super) fn list(path: &str, cancel: Arc<AtomicBool>) -> Result<Vec<FileEntry>, CommandError> {
    let listed = located(path).and_then(|(device, folders)| {
        let folder = portable_path::folder(&device.name, &folders);
        let items = worker::list(device.id, folders, cancel)?;
        Ok(items.into_iter().map(|item| entry(&folder, item)).collect())
    });
    listed.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
            CommandError::PathNotFound(path.to_owned())
        }
        io::ErrorKind::PermissionDenied => CommandError::AccessDenied(path.to_owned()),
        io::ErrorKind::Interrupted => CommandError::IoError(error.to_string()),
        _ => CommandError::SystemError(error.to_string()),
    })
}

fn entry(folder: &str, item: Item) -> FileEntry {
    FileEntry {
        path: portable_path::child(folder, &item.name),
        name: item.name,
        is_dir: item.is_dir,
        is_hidden: item.is_hidden,
        is_system: item.is_system,
        size: item.size,
        modified: item.modified.unwrap_or_default(),
        created: item.created,
        // Previewing it would copy it whole from the phone.
        is_cloud_placeholder: !item.is_dir,
        // A folder's size is unknown, not zero: « Empty » would be wrong.
        is_calculated: !item.is_dir,
        ..Default::default()
    }
}

/// A device open for file operations, on the thread that opened it.
struct OpenDevice {
    session: Session,
    device: Device,
    /// Writing was asked for: the device is opened again for it, once.
    access: Access,
    /// The interface's own session remembers folders this one changed.
    altered: bool,
    // After the session, which needs it.
    _com: ComApartment,
}

pub(super) fn open(path: &str) -> io::Result<Box<dyn PortableSession>> {
    let com = ComApartment::mta_or_existing().map_err(session::failure)?;
    let (device, _) = located(path)?;
    Ok(Box::new(OpenDevice {
        session: Session::open(&device.id, Access::Read)?,
        device,
        access: Access::Read,
        altered: false,
        _com: com,
    }))
}

impl OpenDevice {
    fn names(&self, path: &str) -> io::Result<Vec<String>> {
        let mut names = portable_path::segments(path).ok_or_else(session::missing)?;
        let folders = names.split_off(1);
        if portable_path::same(&self.device.name, &names[0]) {
            Ok(folders)
        } else {
            Err(io::ErrorKind::CrossesDevices.into())
        }
    }

    fn writing(&mut self) -> io::Result<&mut Session> {
        if self.access != Access::Write {
            self.session.open_again(&self.device.id, Access::Write)?;
            self.access = Access::Write;
        }
        self.altered = true;
        Ok(&mut self.session)
    }
}

impl Drop for OpenDevice {
    fn drop(&mut self) {
        if self.altered {
            let device = std::mem::take(&mut self.device.id);
            worker::close(move |id| id == device);
        }
    }
}

impl PortableSession for OpenDevice {
    fn list(&mut self, folder: &str, cancel: &AtomicBool) -> io::Result<Vec<FileEntry>> {
        let names = self.names(folder)?;
        let items = self.session.list(&names, cancel)?;
        let folder = portable_path::folder(&self.device.name, &names);
        Ok(items.into_iter().map(|item| entry(&folder, item)).collect())
    }

    fn entry(&mut self, path: &str) -> io::Result<FileEntry> {
        let names = self.names(path)?;
        if names.is_empty() {
            return Ok(FileEntry {
                path: portable_path::root(&self.device.name),
                name: self.device.name.clone(),
                is_dir: true,
                ..Default::default()
            });
        }
        let item = self.session.item(&names, &AtomicBool::new(false))?;
        let folder = portable_path::folder(&self.device.name, &names[..names.len() - 1]);
        Ok(entry(&folder, item))
    }

    fn read(
        &mut self,
        path: &str,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let names = self.names(path)?;
        self.session.read(&names, receive)
    }

    fn write(
        &mut self,
        file: &NewPortableFile<'_>,
        send: &mut dyn FnMut(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        let folder = self.names(file.folder)?;
        self.writing()?.write(&folder, file, send)
    }

    fn create_folder(&mut self, folder: &str, name: &str) -> io::Result<()> {
        let folder = self.names(folder)?;
        self.writing()?.create_folder(&folder, name)
    }

    fn rename(&mut self, path: &str, name: &str) -> io::Result<()> {
        let names = self.names(path)?;
        self.writing()?.rename(&names, name)
    }

    fn relocate(&mut self, path: &str, folder: &str) -> io::Result<()> {
        let (names, folder) = (self.names(path)?, self.names(folder)?);
        self.writing()?.relocate(&names, &folder)
    }

    fn remove(&mut self, path: &str) -> io::Result<()> {
        let names = self.names(path)?;
        self.writing()?.remove(&names)
    }

    fn free_bytes(&mut self, path: &str) -> io::Result<Option<u64>> {
        let names = self.names(path)?;
        self.session.free_bytes(&names)
    }
}

#[cfg(test)]
#[path = "windows_portable/tests/device.rs"]
mod device_tests;
