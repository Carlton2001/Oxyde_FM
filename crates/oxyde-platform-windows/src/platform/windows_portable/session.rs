//! A device open for one thread. The identifiers it gives its objects hold only while it
//! stays plugged in, so paths are resolved by reading their folders.
use super::super::windows_com::{take_string, PropertyValue};
use super::patience::lost_step;
use super::{bulk, contents, dates, made_by_apple};
use crate::utils::portable_path;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{Error, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::*;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, PROPERTYKEY};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

#[derive(Debug, Clone)]
pub(super) struct Item {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) is_dir: bool,
    pub(super) is_hidden: bool,
    pub(super) is_system: bool,
    pub(super) size: u64,
    /// Unix milliseconds.
    pub(super) modified: Option<u64>,
    pub(super) created: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Read,
    /// Some devices refuse a client that asks to write.
    Write,
}

pub(super) struct Session {
    /// The Plug and Play identifier of the device.
    pub(super) id: String,
    pub(super) device: IPortableDevice,
    pub(super) content: IPortableDeviceContent,
    pub(super) properties: IPortableDeviceProperties,
    keys: IPortableDeviceKeyCollection,
    pub(super) android: OnceCell<bool>,
    /// Until it refuses one.
    pub(super) gives_parts: bool,
    /// The folders read so far, by the names leading to them in lowercase.
    folders: HashMap<Vec<String>, Objects>,
}

/// The objects of a folder by their name in lowercase; none for a name several share,
/// which a path cannot tell apart.
type Objects = HashMap<String, Option<Item>>;

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { self.device.Close() };
    }
}

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn key(names: &[String]) -> Vec<String> {
    names.iter().map(|name| name.to_lowercase()).collect()
}

fn object_key(name: &str) -> String {
    portable_path::segment(name).to_lowercase()
}

pub(super) fn missing() -> io::Error {
    io::ErrorKind::NotFound.into()
}

pub(super) fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Operation cancelled")
}

/// The kind and message of the Win32 error a device or its driver reports.
pub(super) fn failure(error: Error) -> io::Error {
    use windows::Win32::Foundation::*;
    let code = error.code();
    if code == E_ACCESSDENIED {
        return io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32);
    }
    /// The answer of MTP for an object the device no longer has, passed on by the driver.
    const NO_SUCH_OBJECT: HRESULT = HRESULT(0x8004_2009_u32 as i32);
    if code == NO_SUCH_OBJECT {
        return missing();
    }
    // Unplugged, switched to another USB mode, or its driver stopped.
    let gone = [
        ERROR_GEN_FAILURE,
        ERROR_NOT_READY,
        ERROR_DEVICE_NOT_CONNECTED,
        ERROR_NO_SUCH_DEVICE,
        ERROR_DEV_NOT_EXIST,
        ERROR_BAD_COMMAND,
        ERROR_DEVICE_REMOVED,
        ERROR_SEM_TIMEOUT,
        // A phone whose transfers stopped working, until it is plugged in again.
        ERROR_DEVICE_UNREACHABLE,
    ];
    if gone.iter().any(|gone| code == gone.to_hresult())
        || code == E_WPD_DEVICE_NOT_OPEN
        || code == RPC_E_DISCONNECTED
    {
        return io::Error::new(io::ErrorKind::NotConnected, error.message());
    }
    const FACILITY_WIN32: u32 = 0x8007_0000;
    match code.0 as u32 {
        code if code & 0xffff_0000 == FACILITY_WIN32 => {
            io::Error::from_raw_os_error((code & 0xffff) as i32)
        }
        _ => io::Error::other(format!("{} (0x{:08X})", error.message(), code.0)),
    }
}

impl Session {
    pub(super) fn open(id: &str, access: Access) -> io::Result<Self> {
        Self::open_native(id, access).map_err(failure)
    }

    /// Opens the device with all the rights it grants: reading in parts takes that to write,
    /// and so does checking that an iPhone answers what it is asked.
    pub(super) fn open_fully(id: &str) -> io::Result<(Self, Access)> {
        match Self::open(id, Access::Write) {
            Ok(session) if session.is_apple() && !session.in_step() => Err(lost_step()),
            Ok(session) => Ok((session, Access::Write)),
            Err(_) => Ok((Self::open(id, Access::Read)?, Access::Read)),
        }
    }

    /// Opens the device again with other rights, keeping the folders already read.
    pub(super) fn open_again(&mut self, id: &str, access: Access) -> io::Result<()> {
        let mut again = Self::open(id, access)?;
        std::mem::swap(&mut again.folders, &mut self.folders);
        *self = again;
        Ok(())
    }

    pub(super) fn is_apple(&self) -> bool {
        made_by_apple(&self.id)
    }

    fn open_native(id: &str, access: Access) -> Result<Self, Error> {
        let rights = match access {
            Access::Read => GENERIC_READ.0,
            Access::Write => GENERIC_READ.0 | GENERIC_WRITE.0,
        };
        unsafe {
            let client: IPortableDeviceValues =
                CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)?;
            client.SetStringValue(&WPD_CLIENT_NAME, windows::core::w!("Oxyde"))?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0)?;
            client.SetUnsignedIntegerValue(&WPD_CLIENT_DESIRED_ACCESS, rights)?;
            let device: IPortableDevice =
                CoCreateInstance(&PortableDeviceFTM, None, CLSCTX_INPROC_SERVER)?;
            let wide_id = wide(id);
            device.Open(PCWSTR(wide_id.as_ptr()), &client)?;
            let content = device.Content()?;
            let properties = content.Properties()?;
            let keys: IPortableDeviceKeyCollection =
                CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)?;
            for key in [
                WPD_OBJECT_NAME,
                WPD_OBJECT_ORIGINAL_FILE_NAME,
                WPD_OBJECT_CONTENT_TYPE,
                WPD_OBJECT_SIZE,
                WPD_OBJECT_DATE_MODIFIED,
                WPD_OBJECT_DATE_CREATED,
                WPD_OBJECT_ISHIDDEN,
                WPD_OBJECT_ISSYSTEM,
            ] {
                keys.Add(&key)?;
            }
            Ok(Self {
                id: id.to_owned(),
                device,
                content,
                properties,
                keys,
                android: OnceCell::new(),
                gives_parts: true,
                folders: HashMap::new(),
            })
        }
    }

    /// The folder `names` lead to from the root of the device, read again.
    pub(super) fn list(&mut self, names: &[String], cancel: &AtomicBool) -> io::Result<Vec<Item>> {
        let id = self.folder(names, cancel)?;
        let items = contents::in_turn(&mut || self.children(&id, cancel), &mut |_| match cancel
            .load(Ordering::Acquire)
        {
            true => Err(cancelled()),
            false => Ok(()),
        })?;
        let mut objects = Objects::with_capacity(items.len());
        remember(&mut objects, &items);
        self.folders.insert(key(names), objects);
        Ok(items)
    }

    /// The objects that came in `folder`, whose identifier is `id`, since it was read: nothing
    /// is asked about the others, which may be thousands.
    pub(super) fn list_new(&mut self, folder: &[String], id: &str) -> io::Result<Vec<Item>> {
        let key = key(folder);
        let known = self.folders.get(&key);
        let known: HashSet<&str> = known
            .into_iter()
            .flat_map(HashMap::values)
            .flatten()
            .map(|item| item.id.as_str())
            .collect();
        let items = contents::in_turn(
            &mut || {
                let mut ids = self.identifiers(id).map_err(failure)?;
                ids.retain(|id| !known.contains(id.as_str()));
                self.present(id, &mut ids);
                let mut items = Vec::with_capacity(ids.len());
                for id in ids {
                    items.extend(self.properties_of(id).map_err(failure)?);
                }
                Ok(items)
            },
            &mut |_| Ok(()),
        )?;
        remember(self.folders.entry(key).or_default(), &items);
        Ok(items)
    }

    /// The identifier of a folder.
    pub(super) fn folder(&mut self, names: &[String], cancel: &AtomicBool) -> io::Result<String> {
        if names.is_empty() {
            return unsafe { WPD_DEVICE_OBJECT_ID.to_string() }.map_err(io::Error::other);
        }
        let item = self.item(names, cancel)?;
        if item.is_dir {
            Ok(item.id)
        } else {
            Err(io::ErrorKind::NotADirectory.into())
        }
    }

    /// The object `names` lead to. Its folder is read once.
    pub(super) fn item(&mut self, names: &[String], cancel: &AtomicBool) -> io::Result<Item> {
        let (name, folder) = names.split_last().ok_or_else(missing)?;
        let folder_key = key(folder);
        if !self.folders.contains_key(&folder_key) {
            self.list(folder, cancel)?;
        }
        match self.folders[&folder_key].get(&name.to_lowercase()) {
            Some(Some(item)) => Ok(item.clone()),
            Some(None) => Err(io::Error::other(format!(
                "The device has several items named {name}"
            ))),
            None => Err(missing()),
        }
    }

    /// Follows an object created in, or moved to, a folder already read.
    pub(super) fn added(&mut self, folder: &[String], item: Item) {
        if let Some(objects) = self.folders.get_mut(&key(folder)) {
            objects.insert(object_key(&item.name), Some(item));
        }
    }

    /// Forgets an object removed, renamed or moved, and what was read in it.
    pub(super) fn removed(&mut self, names: &[String]) {
        let path = key(names);
        self.folders.retain(|folder, _| !folder.starts_with(&path));
        if let Some((name, folder)) = path.split_last() {
            if let Some(objects) = self.folders.get_mut(folder) {
                objects.remove(name);
            }
        }
    }

    pub(super) fn children(&self, parent: &str, cancel: &AtomicBool) -> io::Result<Vec<Item>> {
        let mut ids = self.identifiers(parent).map_err(failure)?;
        self.present(parent, &mut ids);
        let mut items = Vec::with_capacity(ids.len());
        let started = Instant::now();
        let mut read_at_once = false;
        for (index, id) in ids.iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err(cancelled());
            }
            // Asked one by one, a phone takes 5 to 20 ms for each file it was not asked
            // about since it was plugged in. Asked for the whole folder it takes 1 ms, and
            // its driver then answers for each file without it.
            if !read_at_once
                && index == Self::SAMPLE
                && ids.len() >= 2 * Self::SAMPLE
                && started.elapsed() > Self::SLOW * Self::SAMPLE as u32
            {
                read_at_once = true;
                bulk::prepare(&self.properties, parent, &self.keys, cancel)?;
            }
            items.extend(self.properties_of(id.clone()).map_err(failure)?);
        }
        Ok(items)
    }

    /// Files read one by one before judging the time they take.
    const SAMPLE: usize = 12;
    const SLOW: Duration = Duration::from_millis(2);

    /// Whether a folder or a storage holds nothing, as that of an iPhone that is locked, or
    /// does not allow its photos yet.
    pub(super) fn is_empty(&self, parent: &str) -> bool {
        self.identifiers(parent).is_ok_and(|ids| ids.is_empty())
    }

    fn identifiers(&self, parent: &str) -> Result<Vec<String>, Error> {
        let parent = wide(parent);
        let objects = unsafe {
            self.content
                .EnumObjects(0, PCWSTR(parent.as_ptr()), None::<&IPortableDeviceValues>)?
        };
        let mut ids = Vec::new();
        loop {
            let mut batch = [PWSTR::null(); 64];
            let mut fetched = 0;
            let more: HRESULT = unsafe { objects.Next(&mut batch, &mut fetched) };
            // Owned before anything can fail.
            ids.extend(
                batch
                    .into_iter()
                    .take(fetched as usize)
                    .filter_map(|id| unsafe { take_string(id) }.ok()),
            );
            more.ok()?;
            if more != windows::Win32::Foundation::S_OK {
                return Ok(ids);
            }
        }
    }

    /// None for an object without a name, or removed meanwhile.
    pub(super) fn properties_of(&self, id: String) -> Result<Option<Item>, Error> {
        let wide_id = wide(&id);
        let values = match unsafe {
            self.properties
                .GetValues(PCWSTR(wide_id.as_ptr()), &self.keys)
        } {
            Ok(values) => values,
            Err(error) if is_gone(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(read_item(id, &values))
    }
}

fn remember(objects: &mut Objects, items: &[Item]) {
    for item in items {
        objects
            .entry(object_key(&item.name))
            .and_modify(|object| *object = None)
            .or_insert_with(|| Some(item.clone()));
    }
}

/// The object no longer exists, unlike a device that no longer answers.
fn is_gone(error: &Error) -> bool {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NOT_FOUND};
    [ERROR_NOT_FOUND, ERROR_FILE_NOT_FOUND]
        .iter()
        .any(|gone| error.code() == gone.to_hresult())
}

fn read_item(id: String, values: &IPortableDeviceValues) -> Option<Item> {
    let text = |key: &PROPERTYKEY| -> Option<String> {
        let text = unsafe { take_string(values.GetStringValue(key).ok()?) }.ok()?;
        (!text.is_empty()).then_some(text)
    };
    let flag =
        |key: &PROPERTYKEY| unsafe { values.GetBoolValue(key) }.is_ok_and(|value| value.as_bool());
    let date = |key: &PROPERTYKEY| -> Option<u64> {
        dates::read(&unsafe { PropertyValue::new(values.GetValue(key).ok()?) })
    };
    let kind = unsafe { values.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE) }.unwrap_or_default();
    let storage = kind == WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT;
    // A storage goes by its name; a file by its file name, which keeps its extension.
    let name = if storage {
        text(&WPD_OBJECT_NAME)
    } else {
        text(&WPD_OBJECT_ORIGINAL_FILE_NAME).or_else(|| text(&WPD_OBJECT_NAME))
    }?;
    Some(Item {
        id,
        name,
        is_dir: storage || kind == WPD_CONTENT_TYPE_FOLDER,
        is_hidden: flag(&WPD_OBJECT_ISHIDDEN),
        is_system: flag(&WPD_OBJECT_ISSYSTEM),
        size: unsafe { values.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE) }.unwrap_or_default(),
        modified: date(&WPD_OBJECT_DATE_MODIFIED),
        created: date(&WPD_OBJECT_DATE_CREATED),
    })
}
