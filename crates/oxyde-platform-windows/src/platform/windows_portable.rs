//! Phones, tablets and cameras plugged in USB, which have no drive letter: Windows reaches
//! them through Windows Portable Devices (WPD), as Explorer does. Oxyde browses them at
//! `mtp://<device>/<storage>/<folder>`, under the names they show.

// Windows writes through the `*const u32` and `*const PROPVARIANT` of `GetCount` and `GetAt`,
// as their metadata lacks the direction: `&count` would let the compiler keep the old value.
#![allow(clippy::unnecessary_mut_passed)]

mod bulk;
mod contents;
mod dates;
mod events;
mod mtp;
mod originals;
mod parts;
mod patience;
mod session;
mod worker;

use super::windows_com::{take_string, ComApartment};
use crate::models::{CommandError, DriveInfo, FileEntry};
use crate::platform::{
    NewPortableFile, PortableContent, PortableSession, UnmountedVolume, VolumeError,
    WriteProtection,
};
use crate::utils::change_signal::ChangeSignal;
use crate::utils::portable_path;
use contents::{by_parts, in_turn, whole};
use parts::PART;
use session::{Access, Item, Session};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDeviceManager, PortableDeviceManager, WPD_RESOURCE_DEFAULT, WPD_RESOURCE_THUMBNAIL,
};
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

/// What a device lets be done to a storage it shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Files,
    /// No file, but its own can be deleted: an iPhone.
    Deletions,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Storage {
    name: String,
    takes: Takes,
}

/// Changes of the devices plugged in, or of what they share.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// Wakes the interface, which then lists the devices again.
static SIGNAL: Mutex<Option<Weak<ChangeSignal>>> = Mutex::new(None);
/// The storages each device plugged in was last found to share, and at which change.
static SHARING: Mutex<Option<Sharing>> = Mutex::new(None);
type Sharing = HashMap<String, (u64, Vec<Storage>)>;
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

fn plugged() -> Vec<Device> {
    devices().unwrap_or_else(|error| {
        log::warn!("Cannot list portable devices: {error}");
        Vec::new()
    })
}

fn sharing<T>(read: impl FnOnce(&mut Sharing) -> T) -> T {
    let mut sharing = SHARING.lock().unwrap_or_else(|lock| lock.into_inner());
    read(sharing.get_or_insert_default())
}

/// The devices that share files, as the sidebar lists them. Their space is unknown until it
/// is asked for.
pub(super) fn drives() -> Vec<DriveInfo> {
    let mut devices = plugged();
    let present: Vec<String> = devices.iter().map(|device| device.id.clone()).collect();
    let removed = sharing(|sharing| {
        let known = sharing.len();
        sharing.retain(|id, _| present.contains(id));
        sharing.len() != known
    });
    originals::forget_except(&present);
    if removed {
        worker::close(move |id| !present.iter().any(|present| present == id));
    }
    devices.retain(|device| shares_files(&device.id, ANSWER) == Some(true));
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
            locked: false,
        })
        .collect()
}

/// None from a device that never answered.
fn shares_files(id: &str, timeout: Duration) -> Option<bool> {
    // Read first: a change during the answer is asked about again.
    let change = CHANGES.load(Ordering::Acquire);
    let known = sharing(|sharing| {
        let (at, storages) = sharing.get(id)?;
        Some((*at, !storages.is_empty()))
    });
    if known == Some((change, true)) {
        return Some(true);
    }
    match worker::storages(id.to_owned(), change, timeout) {
        Some(storages) => {
            let shares = !storages.is_empty();
            learn(id, change, storages);
            Some(shares)
        }
        None => known.map(|(_, shares)| shares),
    }
}

/// Keeps the `storages` a device answered to a question asked at `change`.
fn learn(id: &str, change: u64, storages: Vec<Storage>) {
    sharing(|sharing| {
        if sharing.get(id).is_none_or(|(known, _)| *known <= change) {
            sharing.insert(id.to_owned(), (change, storages));
        }
    });
}

/// As `learn`, once nobody waits for the answer any more: the devices are listed again for it.
fn learn_late(id: &str, change: u64, storages: Vec<Storage>) {
    // One that shares nothing would be asked, and late, for ever.
    if storages.is_empty() {
        return;
    }
    learn(id, change, storages);
    wake();
}

/// The devices `drives` just left out, which share nothing: a phone that only charges, or
/// is locked, which Windows does not tell apart.
pub(super) fn unshared() -> Vec<UnmountedVolume> {
    let mut devices = plugged();
    sharing(|sharing| {
        devices.retain(|device| {
            sharing
                .get(&device.id)
                .is_none_or(|(_, storages)| storages.is_empty())
        });
    });
    devices
        .into_iter()
        .map(|device| UnmountedVolume {
            id: portable_path::root(&device.name),
            label: device.name,
            size: 0,
            removable: true,
            portable: true,
            locked: false,
            file_system: None,
            volume_id: None,
            device: None,
            disk_model: None,
            media_type: None,
            physical_id: None,
        })
        .collect()
}

/// Asks again a device of `unshared`, the root of its files if it now shares them.
pub(super) fn shared(root: &str) -> Result<String, VolumeError> {
    let other = |error: io::Error| VolumeError::Other(error.to_string());
    let (device, _) = located(root).map_err(other)?;
    match shares_files(&device.id, 5 * ANSWER) {
        Some(true) => {
            wake();
            Ok(portable_path::root(&device.name))
        }
        Some(false) => Err(VolumeError::SharesNothing),
        None => Err(other(io::ErrorKind::TimedOut.into())),
    }
}

/// Adds the storages that take no file, among those `drives` just found.
pub(super) fn protect(protection: &mut WriteProtection) {
    if sharing(|sharing| sharing.is_empty()) {
        return;
    }
    let devices = plugged();
    sharing(|sharing| {
        for device in devices {
            let storages = sharing.get(&device.id).map(|(_, storages)| storages);
            for storage in storages.into_iter().flatten() {
                let path = portable_path::child(&portable_path::root(&device.name), &storage.name);
                if storage.takes == Takes::Deletions {
                    protection.deletable.push(path.clone());
                }
                protection
                    .mounts
                    .push((path, storage.takes != Takes::Files));
            }
        }
    });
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

/// Whether `path` lies on a device of Apple, by the vendor in its identifier, whose photos
/// did not show that it gives its originals.
pub(super) fn converts_media(path: &str) -> bool {
    is_path(path)
        && located(path)
            .is_ok_and(|(device, _)| made_by_apple(&device.id) && !originals::given(&device.id))
}

/// An iPhone has none of the parts of `parts.rs`: its files are read in one transfer.
pub(super) fn gives_files_whole(path: &str) -> bool {
    is_path(path) && located(path).is_ok_and(|(device, _)| made_by_apple(&device.id))
}

fn made_by_apple(id: &str) -> bool {
    id.to_lowercase().contains("vid_05ac")
}

/// The entries of a device, of a storage or of a folder. Setting `cancel` gives up.
pub(super) fn list(path: &str, cancel: Arc<AtomicBool>) -> Result<Vec<FileEntry>, CommandError> {
    let listed = located(path).and_then(|(device, folders)| {
        let folder = portable_path::folder(&device.name, &folders);
        let items = worker::list(device.id.clone(), folders.clone(), cancel)?;
        if made_by_apple(&device.id) {
            originals::learn(device.id, folders, &items);
        }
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

/// The entry of a file, from the last listing of its folder.
pub(super) fn shown_entry(path: &str) -> io::Result<FileEntry> {
    let (device, names) = located(path)?;
    let (_, folders) = names.split_last().ok_or_else(session::missing)?;
    let folder = portable_path::folder(&device.name, folders);
    let never = Arc::default();
    let item = worker::ask(device.id, never, move |session| {
        session.item(&names, &AtomicBool::new(false))
    })?;
    Ok(entry(&folder, item))
}

/// The most read in one transfer that is never cancelled (see `parts`).
const IN_ONE_TRANSFER: u64 = 64 * 1024 * 1024;

/// Reads a file, some of it or its thumbnail, refused past `limit` bytes. Setting `cancel` gives up
/// between two parts, and the other requests of the interface pass between them too.
pub(super) fn read(
    path: &str,
    content: PortableContent,
    limit: u64,
    cancel: Arc<AtomicBool>,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let (device, names) = located(path)?;
    let item = worker::ask(device.id.clone(), cancel.clone(), move |session| {
        let mut item = session.item(&names, &AtomicBool::new(false))?;
        // A video may have grown since its folder was read.
        if matches!(content, PortableContent::Whole) && !item.is_dir && session.is_android() {
            item.size = session.size_now(&item.id).unwrap_or(item.size);
        }
        Ok(item)
    })?;
    if item.is_dir {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let mut received = 0;
    read_item(&device.id, &item, content, limit, &cancel, &mut |piece| {
        received += piece.len() as u64;
        receive(piece)
    })?;
    // An iPhone that converts a photo gives another size.
    if !matches!(content, PortableContent::Whole) || made_by_apple(&device.id) {
        return Ok(());
    }
    whole(received, item.size, || {
        let id = item.id.clone();
        worker::ask(device.id.clone(), cancel, move |session| {
            Ok(session.size_now(&id))
        })
        .ok()
        .flatten()
    })
}

/// `read`, for `item` of the device `id`.
fn read_item(
    id: &str,
    item: &Item,
    content: PortableContent,
    limit: u64,
    cancel: &Arc<AtomicBool>,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    // Given nothing while the device is busy: see `in_turn`.
    let receive: &mut dyn FnMut(&[u8]) -> io::Result<()> = &mut |piece| {
        if cancel.load(Ordering::Acquire) {
            return Err(session::cancelled());
        }
        if piece.is_empty() {
            return Ok(());
        }
        receive(piece)
    };
    let some = matches!(content, PortableContent::Part { .. });
    let (start, size, resource) = match content {
        PortableContent::Whole => (0, item.size, &WPD_RESOURCE_DEFAULT),
        PortableContent::Part { offset, length } => (offset, length, &WPD_RESOURCE_DEFAULT),
        PortableContent::Thumbnail => (0, 0, &WPD_RESOURCE_THUMBNAIL),
    };
    if size > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    if some || size > u64::from(PART) {
        let mut part = |offset: u64| {
            let file = item.id.clone();
            let length = (size - offset).min(u64::from(PART)) as u32;
            worker::ask(id.to_owned(), cancel.clone(), move |session| {
                session.part(&file, start + offset, length)
            })
        };
        if by_parts(size, &mut part, receive)? {
            return Ok(());
        }
    }
    if some {
        return Err(io::ErrorKind::Unsupported.into());
    }
    if size > u64::from(PART) && made_by_apple(id) {
        return stream_apart(id, item, limit, receive);
    }
    if size > IN_ONE_TRANSFER {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut ask = || {
        let item = item.clone();
        worker::ask(id.to_owned(), cancel.clone(), move |session| {
            let mut bytes = Vec::with_capacity(size as usize);
            session.stream(&item, resource, &mut |piece| {
                bytes.extend_from_slice(piece);
                // It may have grown, and an iPhone that converts a photo announces the size of
                // the original.
                if bytes.len() as u64 > limit {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
                Ok(())
            })?;
            Ok(bytes)
        })
    };
    let bytes = in_turn(&mut ask, receive)?;
    receive(&bytes)
}

/// Reads a file of an iPhone through a session of its own, so that folders are still listed
/// meanwhile. Unlike a Pixel, it bears its transfers being cancelled: a hundred in a row
/// leave it fine, each stopped in 30 ms.
fn stream_apart(
    id: &str,
    item: &Item,
    limit: u64,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let _com = ComApartment::mta_or_existing().map_err(session::failure)?;
    let (session, _) = Session::open_fully(id)?;
    let mut received = 0;
    session.stream_in_turn(item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
        received += piece.len() as u64;
        // A video that is converted announces the size of the original.
        if received > limit {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        receive(piece)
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
    /// Reading only, when the device refused more: writing asks it again.
    access: Access,
    /// The interface's own session remembers folders this one changed.
    altered: bool,
    // After the session, which needs it.
    _com: ComApartment,
}

pub(super) fn open(path: &str) -> io::Result<Box<dyn PortableSession>> {
    let com = ComApartment::mta_or_existing().map_err(session::failure)?;
    let (device, _) = located(path)?;
    let (session, access) = Session::open_fully(&device.id)?;
    Ok(Box::new(OpenDevice {
        session,
        device,
        access,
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

#[cfg(test)]
#[path = "windows_portable/tests/iphone.rs"]
mod iphone_tests;
