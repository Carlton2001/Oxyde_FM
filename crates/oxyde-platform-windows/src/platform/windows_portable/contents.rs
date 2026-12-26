//! What file operations do on a device: contents, folders, names and removals.
use super::super::windows_com::take_string;
use super::dates;
use super::parts::{COPIED_PART, PART};
use super::session::{failure, missing, wide, Item, Session};
use super::Takes;
use crate::platform::NewPortableFile;
use std::io;
use std::sync::atomic::AtomicBool;
use windows::core::{Error, Interface, PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::*;
use windows::Win32::Foundation::{ERROR_NOT_SUPPORTED, E_NOTIMPL, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STGC_DEFAULT, STGM_READ,
};
use windows::Win32::System::Variant::{VT_ERROR, VT_LPWSTR};

/// Pieces of a transfer: large enough for the speed of USB 3, small enough to stop soon.
const PIECE: usize = 1 << 20;

/// Nothing here is given up halfway: only listings are.
static NEVER: AtomicBool = AtomicBool::new(false);

/// Reads `size` bytes `part` by part; false when the device gives none.
pub(super) fn by_parts(
    size: u64,
    part: &mut dyn FnMut(u64) -> io::Result<Option<Vec<u8>>>,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    let mut offset = 0;
    while offset < size {
        let Some(part) = part(offset)? else {
            return Ok(false);
        };
        // Shorter than announced: who receives it knows the size.
        if part.is_empty() {
            break;
        }
        receive(&part)?;
        offset += part.len() as u64;
    }
    Ok(true)
}

impl Session {
    pub(super) fn read(
        &mut self,
        names: &[String],
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let item = self.item(names, &NEVER)?;
        if item.is_dir {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        if item.size > u64::from(PART) {
            let mut part = |offset| self.part(&item.id, offset, COPIED_PART);
            if by_parts(item.size, &mut part, receive)? {
                return Ok(());
            }
        }
        self.stream(&item, &WPD_RESOURCE_DEFAULT, receive)
    }

    /// Reads one of the resources of `item`, the file itself or its thumbnail, in one transfer.
    pub(super) fn stream(
        &self,
        item: &Item,
        resource: &PROPERTYKEY,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let id = wide(&item.id);
        // Cancelled transfers may stop a phone (see `parts`): what is short goes to its end.
        let short = *resource == WPD_RESOURCE_THUMBNAIL || item.size <= u64::from(PART);
        let mut stopped = Ok(());
        let mut suggested = 0;
        let mut stream = None;
        let resources = unsafe { self.content.Transfer() }.map_err(failure)?;
        unsafe {
            resources.GetStream(
                PCWSTR(id.as_ptr()),
                resource,
                STGM_READ.0,
                &mut suggested,
                &mut stream,
            )
        }
        .map_err(failure)?;
        let stream = stream.ok_or_else(missing)?;
        let mut buffer = vec![0; piece(suggested)];
        loop {
            let mut length = 0;
            unsafe {
                stream.Read(
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    Some(&mut length),
                )
            }
            .ok()
            .map_err(failure)?;
            if length == 0 {
                return stopped;
            }
            if stopped.is_ok() {
                stopped = receive(&buffer[..length as usize]);
            }
            if stopped.is_err() && !short {
                // Otherwise the device would send the rest of the file first.
                let _ = unsafe { resources.Cancel() };
                return stopped;
            }
        }
    }

    /// What a storage takes, from what the device says of it and of itself. One that says
    /// nothing is tried: it refuses by itself.
    pub(super) fn takes(&self, storage: &Item) -> Takes {
        let access = self.number(&storage.id, &WPD_STORAGE_ACCESS_CAPABILITY);
        let commands = self.commands().unwrap_or_default();
        let lacks = |command: &PROPERTYKEY| !commands.is_empty() && !commands.contains(command);
        takes(
            access,
            lacks(&WPD_COMMAND_OBJECT_MANAGEMENT_CREATE_OBJECT_WITH_PROPERTIES_AND_DATA),
            lacks(&WPD_COMMAND_OBJECT_MANAGEMENT_DELETE_OBJECTS),
        )
    }

    fn number(&self, id: &str, key: &PROPERTYKEY) -> Option<u32> {
        let id = wide(id);
        let read = || unsafe {
            let keys: IPortableDeviceKeyCollection =
                CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)?;
            keys.Add(key)?;
            self.properties
                .GetValues(PCWSTR(id.as_ptr()), &keys)?
                .GetUnsignedIntegerValue(key)
        };
        read().ok()
    }

    /// The commands the driver accepts for this device.
    fn commands(&self) -> Result<Vec<PROPERTYKEY>, Error> {
        unsafe {
            let commands = self.device.Capabilities()?.GetSupportedCommands()?;
            let mut count = 0;
            commands.GetCount(&mut count)?;
            (0..count)
                .map(|index| {
                    let mut command = PROPERTYKEY::default();
                    commands.GetAt(index, &mut command)?;
                    Ok(command)
                })
                .collect()
        }
    }

    pub(super) fn write(
        &mut self,
        folder: &[String],
        file: &NewPortableFile<'_>,
        send: &mut dyn FnMut(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        let parent = self.free_name(folder, file.name)?;
        let values = new_object(&parent, file.name, &WPD_CONTENT_TYPE_UNSPECIFIED)
            .and_then(|values| {
                unsafe {
                    values.SetGuidValue(&WPD_OBJECT_FORMAT, &WPD_OBJECT_FORMAT_UNSPECIFIED)?;
                    values.SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE, file.size)?;
                    if let Some(date) = file.modified.and_then(dates::value) {
                        values.SetValue(&WPD_OBJECT_DATE_MODIFIED, &date)?;
                    }
                }
                Ok(values)
            })
            .map_err(failure)?;
        let mut stream: Option<IStream> = None;
        let mut suggested = 0;
        unsafe {
            self.content.CreateObjectWithPropertiesAndData(
                &values,
                &mut stream,
                &mut suggested,
                std::ptr::null_mut(),
            )
        }
        .map_err(failure)?;
        let stream = stream.ok_or_else(missing)?;
        let sent = send_all(&stream, file.size, piece(suggested), send);
        let created = sent.and_then(|()| {
            unsafe { stream.Commit(STGC_DEFAULT) }.map_err(failure)?;
            created_object(&stream).map_err(failure)
        });
        let id = match created {
            Ok(id) => id,
            Err(error) => {
                if let Ok(data) = stream.cast::<IPortableDeviceDataStream>() {
                    let _ = unsafe { data.Cancel() };
                }
                drop(stream);
                self.remove_partial(folder, file.name);
                return Err(error);
            }
        };
        self.follow(folder, id, file.name)
    }

    /// A stopped transfer may leave the beginning of its file on the device. Its name was
    /// free before: what bears it now is that file.
    fn remove_partial(&mut self, folder: &[String], name: &str) {
        let left = self
            .list(folder, &NEVER)
            .map(|items| items.into_iter().filter(|item| item.name == name));
        match left {
            Ok(items) => {
                for item in items.filter(|item| !item.is_dir) {
                    if let Err(error) = self.remove_object(&item) {
                        log::warn!("Partial file left on the device: {error}");
                    }
                }
                let _ = self.list(folder, &NEVER);
            }
            Err(error) => log::warn!("Partial file not looked for on the device: {error}"),
        }
    }

    pub(super) fn create_folder(&mut self, folder: &[String], name: &str) -> io::Result<()> {
        let parent = self.free_name(folder, name)?;
        let mut id = PWSTR::null();
        new_object(&parent, name, &WPD_CONTENT_TYPE_FOLDER)
            .and_then(|values| unsafe {
                self.content
                    .CreateObjectWithPropertiesOnly(&values, &mut id)
            })
            .map_err(failure)?;
        let id = unsafe { take_string(id) }.map_err(failure)?;
        self.follow(folder, id, name)
    }

    pub(super) fn rename(&mut self, names: &[String], name: &str) -> io::Result<()> {
        let item = self.item(names, &NEVER)?;
        let (_, folder) = names.split_last().ok_or_else(missing)?;
        if item.name == name {
            return Ok(());
        }
        // Only its case may change under a name already its own.
        if !crate::utils::portable_path::same(&item.name, name) {
            self.free_name(folder, name)?;
        }
        let id = wide(&item.id);
        let name = wide(name);
        let results = values()
            .and_then(|values| unsafe {
                values.SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME, PCWSTR(name.as_ptr()))?;
                self.properties.SetValues(PCWSTR(id.as_ptr()), &values)
            })
            .map_err(failure)?;
        // The call succeeds even when the device refuses the name.
        if let Ok(refused) = unsafe { results.GetErrorValue(&WPD_OBJECT_ORIGINAL_FILE_NAME) } {
            refused.ok().map_err(failure)?;
        }
        self.removed(names);
        self.follow(folder, item.id, "")
    }

    pub(super) fn relocate(&mut self, names: &[String], folder: &[String]) -> io::Result<()> {
        let item = self.item(names, &NEVER)?;
        let parent = wide(&self.free_name(folder, &item.name)?);
        let mut results = None;
        let ids = identifiers(&item.id).map_err(failure)?;
        let moved = unsafe {
            self.content
                .Move(&ids, PCWSTR(parent.as_ptr()), &mut results)
        };
        moved
            .and_then(|()| first_error(results))
            .map_err(unsupported)?;
        self.removed(names);
        // Its new identifier is unknown: the folder is read again when needed.
        self.list(folder, &NEVER).map(|_| ())
    }

    pub(super) fn remove(&mut self, names: &[String]) -> io::Result<()> {
        // A storage is no item to remove.
        if names.len() < 2 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let item = self.item(names, &NEVER)?;
        self.remove_tree(&item)?;
        self.removed(names);
        Ok(())
    }

    fn remove_tree(&self, item: &Item) -> io::Result<()> {
        if item.is_dir {
            for child in self.children(&item.id, &NEVER)? {
                self.remove_tree(&child)?;
            }
        }
        self.remove_object(item)
    }

    /// The contents of a folder are removed before, one by one: a large one can be stopped.
    fn remove_object(&self, item: &Item) -> io::Result<()> {
        if self.remove_quietly(item)? {
            return Ok(());
        }
        let mut results = None;
        let ids = identifiers(&item.id).map_err(failure)?;
        unsafe {
            self.content.Delete(
                PORTABLE_DEVICE_DELETE_NO_RECURSION.0 as u32,
                &ids,
                &mut results,
            )
        }
        .and_then(|()| first_error(results))
        .map_err(failure)
    }

    pub(super) fn free_bytes(&mut self, names: &[String]) -> io::Result<Option<u64>> {
        let storage = names.get(..1).ok_or_else(missing)?;
        let id = wide(&self.folder(storage, &NEVER)?);
        let read = || unsafe {
            let keys: IPortableDeviceKeyCollection =
                CoCreateInstance(&PortableDeviceKeyCollection, None, CLSCTX_INPROC_SERVER)?;
            keys.Add(&WPD_STORAGE_FREE_SPACE_IN_BYTES)?;
            self.properties
                .GetValues(PCWSTR(id.as_ptr()), &keys)?
                .GetUnsignedLargeIntegerValue(&WPD_STORAGE_FREE_SPACE_IN_BYTES)
        };
        Ok(read().ok())
    }

    /// The identifier of `folder`, which must not hold `name` yet: a device may take a
    /// second item of one name, or write over the first.
    fn free_name(&mut self, folder: &[String], name: &str) -> io::Result<String> {
        // Storages are not folders one adds to.
        if folder.is_empty() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let parent = self.folder(folder, &NEVER)?;
        let mut names = folder.to_vec();
        names.push(crate::utils::portable_path::segment(name));
        match self.item(&names, &NEVER) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(parent),
            Err(error) => Err(error),
        }
    }

    /// Adds an object just made to what is known of `folder`. With `name`, the device must
    /// have kept it: Android replaces the characters it refuses.
    fn follow(&mut self, folder: &[String], id: String, name: &str) -> io::Result<()> {
        let item = self
            .properties_of(id)
            .map_err(failure)?
            .ok_or_else(missing)?;
        if !name.is_empty() && item.name != name {
            log::debug!("The device gave another name to the item created");
        }
        self.added(folder, item);
        Ok(())
    }
}

/// The strictest of what the storage says, and of the commands the device lacks.
fn takes(access: Option<u32>, no_creation: bool, no_deletion: bool) -> Takes {
    let access = access.map(|access| WPD_STORAGE_ACCESS_CAPABILITY_VALUES(access as i32));
    let fixed = access == Some(WPD_STORAGE_ACCESS_CAPABILITY_READ_ONLY_WITHOUT_OBJECT_DELETION);
    let no_file = access == Some(WPD_STORAGE_ACCESS_CAPABILITY_READ_ONLY_WITH_OBJECT_DELETION);
    match (no_creation || no_file, no_deletion) {
        _ if fixed => Takes::Nothing,
        (true, true) => Takes::Nothing,
        (true, false) => Takes::Deletions,
        (false, _) => Takes::Files,
    }
}

fn piece(suggested: u32) -> usize {
    // A whole number of the pieces the device prefers.
    let suggested = (suggested as usize).clamp(1, PIECE);
    PIECE / suggested * suggested
}

fn send_all(
    stream: &IStream,
    size: u64,
    piece: usize,
    send: &mut dyn FnMut(&mut [u8]) -> io::Result<usize>,
) -> io::Result<()> {
    let mut buffer = vec![0; piece];
    let mut total = 0;
    loop {
        let length = send(&mut buffer)?;
        if length == 0 {
            break;
        }
        total += length as u64;
        // Announced sizes hold: a device would wait for the rest, or cut the file.
        if total > size {
            return Err(size_changed());
        }
        let mut rest = &buffer[..length];
        while !rest.is_empty() {
            let mut written = 0;
            unsafe { stream.Write(rest.as_ptr().cast(), rest.len() as u32, Some(&mut written)) }
                .ok()
                .map_err(failure)?;
            if written == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            rest = &rest[(written as usize).min(rest.len())..];
        }
    }
    if total == size {
        Ok(())
    } else {
        Err(size_changed())
    }
}

fn size_changed() -> io::Error {
    io::Error::other("The file changed size while it was copied")
}

fn created_object(stream: &IStream) -> Result<String, Error> {
    unsafe { take_string(stream.cast::<IPortableDeviceDataStream>()?.GetObjectID()?) }
}

fn values() -> Result<IPortableDeviceValues, Error> {
    unsafe { CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER) }
}

fn new_object(
    parent: &str,
    name: &str,
    kind: &windows::core::GUID,
) -> Result<IPortableDeviceValues, Error> {
    let values = values()?;
    let (parent, name) = (wide(parent), wide(name));
    unsafe {
        values.SetStringValue(&WPD_OBJECT_PARENT_ID, PCWSTR(parent.as_ptr()))?;
        values.SetStringValue(&WPD_OBJECT_NAME, PCWSTR(name.as_ptr()))?;
        values.SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME, PCWSTR(name.as_ptr()))?;
        values.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, kind)?;
    }
    Ok(values)
}

fn identifiers(id: &str) -> Result<IPortableDevicePropVariantCollection, Error> {
    let mut id = wide(id);
    // Borrows `id`, which the collection copies: dropped, it would free it.
    let mut value = std::mem::ManuallyDrop::new(PROPVARIANT::default());
    unsafe {
        let ids: IPortableDevicePropVariantCollection = CoCreateInstance(
            &PortableDevicePropVariantCollection,
            None,
            CLSCTX_INPROC_SERVER,
        )?;
        let inner = &mut value.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = PWSTR(id.as_mut_ptr());
        ids.Add(&*value)?;
        Ok(ids)
    }
}

/// The call succeeds even when the device refuses its only object.
fn first_error(results: Option<IPortableDevicePropVariantCollection>) -> Result<(), Error> {
    let Some(results) = results else {
        return Ok(());
    };
    let mut count = 0;
    unsafe { results.GetCount(&mut count)? };
    for index in 0..count {
        let mut value = PROPVARIANT::default();
        unsafe { results.GetAt(index, &mut value)? };
        let value = unsafe { &value.Anonymous.Anonymous };
        if value.vt == VT_ERROR {
            windows::core::HRESULT(unsafe { value.Anonymous.scode }).ok()?;
        }
    }
    Ok(())
}

fn unsupported(error: Error) -> io::Error {
    if error.code() == E_NOTIMPL || error.code() == ERROR_NOT_SUPPORTED.to_hresult() {
        return io::ErrorKind::Unsupported.into();
    }
    failure(error)
}

#[cfg(test)]
#[path = "tests/contents.rs"]
mod tests;
