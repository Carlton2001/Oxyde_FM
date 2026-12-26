//! Operations of MTP asked of the device as they are, which the driver passes on. It allows
//! them only to a session open for writing.
use super::super::windows_com::take_string;
use super::session::{failure, wide, Item, Session};
use std::collections::HashSet;
use std::io;
use windows::core::{Error, HRESULT, PCWSTR};
use windows::Win32::Devices::PortableDevices::*;
use windows::Win32::Foundation::{E_UNEXPECTED, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VT_UI4;

pub(super) const DEVICE_INFO: u32 = 0x1001;
pub(super) const STORAGES: u32 = 0x1004;
const GET_OBJECT_HANDLES: u32 = 0x1007;
const DELETE_OBJECT: u32 = 0x100B;
const OBJECT_PROPERTY: u32 = 0x9803;
/// The property that tells the size of an object, on eight bytes.
const OBJECT_SIZE: u32 = 0xDC04;
/// `GetPartialObject64` of Android, which tells its devices from the others.
pub(super) const PARTIAL_OBJECT: u32 = 0x95C1;
const DONE: u32 = 0x2001;
const NO_SUCH_OBJECT: u32 = 0x2009;
const WRITE_PROTECTED: u32 = 0x200D;
const ACCESS_DENIED: u32 = 0x200F;
/// All storages, or the root of one.
const ALL: u32 = u32::MAX;

fn command(key: &PROPERTYKEY) -> Result<IPortableDeviceValues, Error> {
    unsafe {
        let values: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)?;
        values.SetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY, &key.fmtid)?;
        values.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, key.pid)?;
        Ok(values)
    }
}

fn prepared(
    key: &PROPERTYKEY,
    operation: u32,
    parameters: &[u32],
) -> Result<IPortableDeviceValues, Error> {
    unsafe {
        let list: IPortableDevicePropVariantCollection = CoCreateInstance(
            &PortableDevicePropVariantCollection,
            None,
            CLSCTX_INPROC_SERVER,
        )?;
        for parameter in parameters {
            list.Add(&PROPVARIANT::from(*parameter))?;
        }
        let values = command(key)?;
        values.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, operation)?;
        let parameters = &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS;
        values.SetIPortableDevicePropVariantCollectionValue(parameters, &list)?;
        Ok(values)
    }
}

/// An answer of the device as the driver passes it on by itself.
const fn code(answer: u32) -> HRESULT {
    HRESULT((0x8004_0000 | answer) as i32)
}

fn refused(operation: u32, answer: u32) -> Error {
    let message = format!("The device answered 0x{answer:04X} to 0x{operation:04X}");
    Error::new(code(answer), message)
}

/// Whether the device lost the thread of its session: not open, an unexpected request, or an
/// unfinished transfer.
pub(super) fn is_lost(error: &Error) -> bool {
    [0x2003, 0x2004, 0x2007].map(code).contains(&error.code())
}

/// The handle MTP knows an object by, from the identifier the driver makes of it.
pub(super) fn handle(id: &str) -> Option<u32> {
    u32::from_str_radix(id.strip_prefix('o')?, 16).ok()
}

/// The storage and the parent by which MTP knows the contents of an object of the driver.
fn place(id: &str) -> Option<(u32, u32)> {
    let storage = |id: &str| u32::from_str_radix(id.strip_prefix('s')?, 16).ok();
    match handle(id) {
        Some(handle) => Some((ALL, handle)),
        None => storage(id).map(|storage| (storage, ALL)),
    }
}

/// The handles of an answer: how many, then each of them.
fn handles(answer: &[u8]) -> Option<HashSet<u32>> {
    let mut numbers = answer
        .chunks_exact(4)
        .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
    let count = numbers.next()? as usize;
    let handles: HashSet<u32> = numbers.take(count).collect();
    (handles.len() == count).then_some(handles)
}

impl Session {
    /// Whether the device runs Android, asked once.
    pub(super) fn is_android(&self) -> bool {
        *self.android.get_or_init(|| {
            self.operations()
                .is_ok_and(|all| all.contains(&PARTIAL_OBJECT))
        })
    }

    /// Deletes a file or an empty folder unknown to the driver, which goes on listing it: see
    /// `present`. False on a device other than Android.
    ///
    /// The driver tells its other clients what it deletes. Explorer then asks it where that
    /// object is, from its persistent identifier, and the driver reads the whole phone to find
    /// what is gone. Nothing else is answered meanwhile: ten minutes on a Pixel 7.
    pub(super) fn remove_quietly(&self, item: &Item) -> io::Result<bool> {
        let Some(handle) = handle(&item.id).filter(|_| self.is_android()) else {
            return Ok(false);
        };
        // Android deletes a folder with all it holds, even what the driver did not list.
        if item.is_dir {
            let held = self
                .request(GET_OBJECT_HANDLES, &[ALL, 0, handle])
                .map_err(failure)?;
            if handles(&held).is_none_or(|held| !held.is_empty()) {
                return Err(io::ErrorKind::DirectoryNotEmpty.into());
            }
        }
        match self.order(DELETE_OBJECT, &[handle, 0]).map_err(failure)? {
            DONE | NO_SUCH_OBJECT => Ok(true),
            WRITE_PROTECTED..=ACCESS_DENIED => Err(io::ErrorKind::PermissionDenied.into()),
            answer => Err(failure(refused(DELETE_OBJECT, answer))),
        }
    }

    /// Leaves out of `ids`, the contents of `parent` for the driver, what the device no longer
    /// has.
    pub(super) fn present(&self, parent: &str, ids: &mut Vec<String>) {
        let Some((storage, parent)) = place(parent) else {
            return;
        };
        if ids.is_empty() || !self.is_android() {
            return;
        }
        match self.request(GET_OBJECT_HANDLES, &[storage, 0, parent]) {
            Ok(answer) => {
                if let Some(present) = handles(&answer) {
                    ids.retain(|id| handle(id).is_none_or(|handle| present.contains(&handle)));
                }
            }
            Err(error) => log::debug!("The device does not list its objects: {error}"),
        }
    }

    /// The size of the object `id` now, when the device tells it. The driver keeps the one it
    /// first saw, even of a video that was still being filmed.
    pub(super) fn size_now(&self, id: &str) -> Option<u64> {
        match self.request(OBJECT_PROPERTY, &[handle(id)?, OBJECT_SIZE]) {
            Ok(answer) => Some(u64::from_le_bytes(answer.try_into().ok()?)),
            Err(error) => {
                log::debug!("The device does not tell the size of a file: {error}");
                None
            }
        }
    }

    /// The operations of the device's maker.
    pub(super) fn operations(&self) -> Result<Vec<u32>, Error> {
        let answer = self.send(&command(&WPD_COMMAND_MTP_EXT_GET_SUPPORTED_VENDOR_OPCODES)?)?;
        unsafe {
            let codes = answer.GetIPortableDevicePropVariantCollectionValue(
                &WPD_PROPERTY_MTP_EXT_VENDOR_OPERATION_CODES,
            )?;
            let mut count = 0;
            codes.GetCount(&mut count)?;
            let mut operations = Vec::with_capacity(count as usize);
            for index in 0..count {
                let mut code = PROPVARIANT::default();
                codes.GetAt(index, &mut code)?;
                let code = &code.Anonymous.Anonymous;
                if code.vt == VT_UI4 {
                    operations.push(code.Anonymous.ulVal);
                }
            }
            Ok(operations)
        }
    }

    fn send(&self, values: &IPortableDeviceValues) -> Result<IPortableDeviceValues, Error> {
        unsafe {
            let answer = self.device.SendCommand(0, values)?;
            answer.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT)?.ok()?;
            Ok(answer)
        }
    }

    /// The code the device answers to an operation that carries no data.
    fn order(&self, operation: u32, parameters: &[u32]) -> Result<u32, Error> {
        let key = &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE;
        unsafe {
            self.send(&prepared(key, operation, parameters)?)?
                .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)
        }
    }

    /// What the device answers to an operation.
    pub(super) fn request(&self, operation: u32, parameters: &[u32]) -> Result<Vec<u8>, Error> {
        let key = &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ;
        let started = self.send(&prepared(key, operation, parameters)?)?;
        let (transfer, total) = unsafe {
            let transfer = started.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT)?;
            let total = &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE;
            (
                wide(&take_string(transfer)?),
                started.GetUnsignedLargeIntegerValue(total),
            )
        };
        let transfer = PCWSTR(transfer.as_ptr());
        let bytes = total.and_then(|total| self.receive(transfer, total as usize));
        // Whatever was read: the device takes no other request before.
        let ended = unsafe {
            let end = command(&WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER)?;
            end.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, transfer)?;
            self.send(&end)?
                .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)?
        };
        if ended != DONE {
            return Err(refused(operation, ended));
        }
        bytes
    }

    fn receive(&self, transfer: PCWSTR, total: usize) -> Result<Vec<u8>, Error> {
        let room = vec![0; total];
        let mut bytes = Vec::with_capacity(total);
        while bytes.len() < total {
            let left = &room[bytes.len()..];
            unsafe {
                let read = command(&WPD_COMMAND_MTP_EXT_READ_DATA)?;
                read.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, transfer)?;
                read.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, left)?;
                read.SetUnsignedIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
                    left.len() as u32,
                )?;
                let answer = self.send(&read)?;
                let (mut data, mut length) = (std::ptr::null_mut(), 0);
                let filled = &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ;
                let filled = answer.GetUnsignedIntegerValue(filled)?;
                answer.GetBufferValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                    &mut data,
                    &mut length,
                )?;
                let filled = filled.min(length).min(left.len() as u32) as usize;
                if filled > 0 {
                    bytes.extend_from_slice(std::slice::from_raw_parts(data, filled));
                }
                CoTaskMemFree(Some(data.cast()));
                if filled == 0 {
                    return Err(Error::new(E_UNEXPECTED, "The device stopped a transfer"));
                }
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
#[path = "tests/mtp.rs"]
mod tests;
