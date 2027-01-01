//! What file operations do on a device: contents, folders, names and removals.
use super::super::windows_com::{take_string, ComApartment};
use super::dates;
use super::parts::{COPIED_PART, PART};
use super::patience;
use super::session::{failure, missing, wide, Item, Session};
use super::Takes;
use crate::platform::NewPortableFile;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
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

/// The most kept of a file announced as short, which may have grown by gigabytes since, as a
/// video being filmed.
const GATHERED: usize = 2 * PART as usize;

/// Keeps `piece` after the others, to be given at once at the end, or gives all to `receive`
/// past `most` bytes. `given` counts what it was given.
fn gather(
    kept: &mut Vec<u8>,
    piece: &[u8],
    most: usize,
    given: &mut u64,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if *given == 0 && kept.len().saturating_add(piece.len()) <= most {
        kept.extend_from_slice(piece);
        return Ok(());
    }
    let kept = std::mem::take(kept);
    for piece in [kept.as_slice(), piece] {
        if !piece.is_empty() {
            *given += piece.len() as u64;
            receive(piece)?;
        }
    }
    Ok(())
}

/// A stream another thread reads while this one does not.
struct Lent<'a>(&'a IStream);

// SAFETY: every thread that reads a device is in the multithreaded apartment.
unsafe impl Send for Lent<'_> {}

impl Lent<'_> {
    /// Whether more may follow.
    fn lose(&self, buffer: &mut [u8]) -> bool {
        let _com = ComApartment::mta_or_existing();
        next(self.0, buffer).is_ok_and(|length| length > 0)
    }
}

/// Reads what comes next in `stream`: nothing at its end.
fn next(stream: &IStream, buffer: &mut [u8]) -> io::Result<usize> {
    let mut length = 0;
    let room = buffer.len() as u32;
    unsafe { stream.Read(buffer.as_mut_ptr().cast(), room, Some(&mut length)) }
        .ok()
        .map_err(failure)?;
    Ok(length as usize)
}

/// Before asking again a device that another session holds for the length of a file.
const BUSY: Duration = Duration::from_millis(20);

/// Waits for the end of a transfer of another session, which some devices, as an iPhone, let
/// nothing pass. `error` tells one that has not begun; `receive` is given nothing, and can
/// stop.
fn wait_for_turn(
    error: io::Error,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if error.kind() != io::ErrorKind::ResourceBusy {
        return Err(error);
    }
    receive(&[])?;
    std::thread::sleep(BUSY);
    Ok(())
}

/// Repeats `ask` while another session holds the device; `receive` as in `wait_for_turn`.
pub(super) fn in_turn<T>(
    ask: &mut dyn FnMut() -> io::Result<T>,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<T> {
    loop {
        match ask() {
            Ok(answer) => return Ok(answer),
            Err(error) => wait_for_turn(error, receive)?,
        }
    }
}

/// Gives `piece` once a pause that refuses it is over: between two parts, nothing is under way.
fn give(piece: &[u8], receive: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    loop {
        match receive(piece) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => receive(&[])?,
            given => return given,
        }
    }
}

/// Reads `size` bytes `part` by part; false when the device gives none.
pub(super) fn by_parts(
    size: u64,
    part: &mut dyn FnMut(u64) -> io::Result<Option<Vec<u8>>>,
    receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    let mut offset = 0;
    while offset < size {
        let Some(part) = in_turn(&mut || part(offset), receive)? else {
            return Ok(false);
        };
        // Shorter than announced: see `whole`.
        if part.is_empty() {
            break;
        }
        give(&part, receive)?;
        offset += part.len() as u64;
    }
    Ok(true)
}

/// Refuses a file that ends before its size, which would pass for a whole one: a move would
/// then remove it. `now` asks the device again, which may have shortened it since.
pub(super) fn whole(received: u64, size: u64, now: impl FnOnce() -> Option<u64>) -> io::Result<()> {
    if received >= size {
        return Ok(());
    }
    let size = now().unwrap_or(size);
    if received >= size {
        return Ok(());
    }
    let message = format!("The device gave {received} bytes out of {size}");
    Err(io::Error::new(io::ErrorKind::UnexpectedEof, message))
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
        let (mut size, mut received) = (item.size, 0);
        let mut receive = |piece: &[u8]| {
            receive(piece)?;
            received += piece.len() as u64;
            Ok(())
        };
        let mut read = false;
        if size > u64::from(PART) && self.is_android() {
            // Parts are asked up to that size, not to the end of the file.
            size = self.size_now(&item.id).unwrap_or(size);
            let mut part = |offset| self.part(&item.id, offset, COPIED_PART);
            read = by_parts(size, &mut part, &mut receive)?;
        }
        if !read {
            self.stream_in_turn(&item, &WPD_RESOURCE_DEFAULT, &mut receive)?;
        }
        // An iPhone that converts a photo gives another size: see `stream`.
        if self.is_apple() {
            return Ok(());
        }
        whole(received, size, || self.size_now(&item.id))
    }

    /// `stream`, once no other session holds the device.
    pub(super) fn stream_in_turn(
        &self,
        item: &Item,
        resource: &PROPERTYKEY,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        loop {
            let mut begun = false;
            let read = self.stream(item, resource, &mut |piece| {
                begun = true;
                receive(piece)
            });
            match read {
                Err(error) if !begun => wait_for_turn(error, receive)?,
                read => return read,
            }
        }
    }

    /// Reads one of the resources of `item`, the file itself or its thumbnail, in one transfer.
    /// `WouldBlock` when `receive` kept an iPhone waiting too long: see `patience`.
    pub(super) fn stream(
        &self,
        item: &Item,
        resource: &PROPERTYKEY,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        // Cancelled transfers may stop a phone (see `parts`): what is short goes to its end,
        // whatever becomes of it.
        let short = *resource == WPD_RESOURCE_THUMBNAIL || item.size <= u64::from(PART);
        let resources = unsafe { self.content.Transfer() }.map_err(failure)?;
        let (mut received, mut whole) = (0, Vec::new());
        let mut stopped = Ok(());
        let read = if short {
            // The photo an iPhone converts may be longer than announced, and is read in time.
            let most = if self.is_apple() {
                usize::MAX
            } else {
                GATHERED
            };
            self.pieces(&resources, item, resource, false, &mut |piece| {
                stopped = gather(&mut whole, piece, most, &mut received, receive);
                stopped.is_ok()
            })
        } else {
            let watched = self.is_apple();
            self.pieces(&resources, item, resource, watched, &mut |piece| {
                received += piece.len() as u64;
                stopped = receive(piece);
                stopped.is_ok()
            })
        };
        stopped?;
        // An iPhone that converts a photo gives another size too.
        let size = received + whole.len() as u64;
        let doubtful = match &read {
            Ok(()) => *resource == WPD_RESOURCE_DEFAULT && size != item.size,
            Err(error) => !matches!(
                error.kind(),
                io::ErrorKind::ResourceBusy | io::ErrorKind::NotConnected
            ),
        };
        if doubtful && self.is_apple() && !self.in_step() {
            return Err(self.out_of_step());
        }
        read?;
        match whole.is_empty() {
            true => Ok(()),
            false => receive(&whole),
        }
    }

    /// Gives a resource piece by piece to `take`, which returns false to cancel the transfer.
    /// `watched` when it may take long: see `patience`.
    fn pieces(
        &self,
        resources: &IPortableDeviceResources,
        item: &Item,
        resource: &PROPERTYKEY,
        watched: bool,
        take: &mut dyn FnMut(&[u8]) -> bool,
    ) -> io::Result<()> {
        let id = wide(&item.id);
        let mut suggested = 0;
        let mut stream = None;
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
        let size = piece(suggested);
        let each = |take: &mut dyn FnMut(&[u8]) -> bool| {
            let mut buffer = vec![0; size];
            loop {
                let length = next(&stream, &mut buffer)?;
                if length == 0 {
                    return Ok(());
                }
                if !take(&buffer[..length]) {
                    // Otherwise the device would send the rest of the file first.
                    let _ = unsafe { resources.Cancel() };
                    return Ok(());
                }
            }
        };
        if !watched {
            return each(take);
        }
        let (lent, mut scrap, mut lost) = (Lent(&stream), Vec::new(), false);
        let lose = move || {
            scrap.resize(size, 0);
            lent.lose(&mut scrap)
        };
        patience::watched(None, lose, |kept| {
            each(&mut |piece| {
                let (more, late) = kept.during(|| take(piece));
                lost |= late;
                more && !late
            })
        })?;
        match lost {
            true => Err(io::ErrorKind::WouldBlock.into()),
            false => Ok(()),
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
        // Another program may have given it the name since the folder was read.
        if !self.list_new(folder, &parent)?.is_empty() {
            self.free_name(folder, file.name)?;
        }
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
        let mut given = 0;
        let sent = send_all(&stream, file.size, piece(suggested), &mut |buffer| {
            let length = send(buffer)?;
            given += length as u64;
            Ok(length)
        });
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
                self.remove_partial(folder, &parent, file, given);
                return Err(error);
            }
        };
        self.follow(folder, id, file.name)
    }

    /// A stopped transfer may leave the beginning of its file in `folder`, whose identifier is
    /// `parent`. Its name was free just before: it is the only object that came under it since,
    /// and holds no more than the bytes `given`. In doubt, nothing is removed: a phone has no
    /// trash.
    fn remove_partial(
        &mut self,
        folder: &[String],
        parent: &str,
        file: &NewPortableFile<'_>,
        given: u64,
    ) {
        let new = match self.list_new(folder, parent) {
            Ok(new) => new,
            Err(error) => {
                log::warn!("Partial file not looked for on the device: {error}");
                return;
            }
        };
        match partial(&new, file.name) {
            Ok(Some(item)) => {
                // The driver may keep the announced size, which an Android phone tells better.
                let (size, announced) = match self.is_android() {
                    true => (self.size_now(&item.id), None),
                    false => (Some(item.size), Some(file.size)),
                };
                if !fits(size, given, announced) {
                    log::warn!(
                        "File left on the device: of {size:?} bytes, it is not the one begun"
                    );
                } else if let Err(error) = self.remove_object(item) {
                    log::warn!("Partial file left on the device: {error}");
                }
            }
            Ok(None) => {}
            Err(several) => {
                log::warn!("Partial file left on the device: {several} files came under its name")
            }
        }
        let _ = self.list(folder, &NEVER);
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
        // Its new identifier is unknown: what came in the folder tells it, without a question
        // about each file already there. Otherwise the folder is read again.
        let parent = self.folder(folder, &NEVER)?;
        let new = self.list_new(folder, &parent)?;
        if new.iter().filter(|new| new.name == item.name).count() != 1 {
            self.list(folder, &NEVER)?;
        }
        Ok(())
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

/// The file a transfer to `name` left among the `new` objects of its folder. How many there are
/// when it cannot be told from those of other programs.
fn partial<'a>(new: &'a [Item], name: &str) -> Result<Option<&'a Item>, usize> {
    let mut named = new.iter().filter(|item| !item.is_dir && item.name == name);
    match (named.next(), named.count()) {
        (Some(_), others @ 1..) => Err(others + 1),
        (item, _) => Ok(item),
    }
}

/// Whether a file of this `size`, when known, may be what a transfer stopped after `given` bytes
/// left. The driver may tell the size `announced` for it.
fn fits(size: Option<u64>, given: u64, announced: Option<u64>) -> bool {
    size.is_some_and(|size| size <= given || Some(size) == announced)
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
