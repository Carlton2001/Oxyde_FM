//! Rights an item takes from the folder it is put in. The Recycle Bin gives its own to all it
//! receives, and a rename keeps them: once back, an item has to inherit from its folder again.
//! Handles only, each opened in the folder held above it: no link is followed.
use oxyde_platform_api::systems::path_parents::HeldParents;
use std::ffi::{c_void, OsString};
use std::fs::File;
use std::io;
use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE};
use windows::Win32::Security::{
    AddAce, CreatePrivateObjectSecurityEx, DestroyPrivateObjectSecurity, GetAce,
    GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetSecurityDescriptorGroup, GetSecurityDescriptorLength, GetSecurityDescriptorOwner,
    InitializeAcl, InitializeSecurityDescriptor, SetKernelObjectSecurity,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetSecurityDescriptorGroup,
    SetSecurityDescriptorOwner, ACCESS_DENIED_ACE, ACE_HEADER, ACE_REVISION, ACL,
    DACL_SECURITY_INFORMATION, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION, INHERITED_ACE,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_DESCRIPTOR, SEF_AVOID_OWNER_CHECK, SEF_AVOID_PRIVILEGE_CHECK, SEF_DACL_AUTO_INHERIT,
    SE_DACL_AUTO_INHERITED, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_PROTECTED,
    UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, READ_CONTROL, WRITE_DAC,
};
use windows::Win32::System::SystemServices::ACCESS_DENIED_ACE_TYPE;

const SHARED: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0;
/// None of them conflicts with a program using the item.
const RIGHTS: u32 = READ_CONTROL.0 | WRITE_DAC.0 | FILE_READ_ATTRIBUTES.0;

/// Has `item`, now in `folder`, and all it holds inherit from there again. What was given to an
/// item itself stays, and one that inherits nothing is left alone with what it holds. All that
/// can be is done; the first failure is told. `item` is held as for its rename.
pub(super) fn inherit(item: File, parents: &HeldParents) -> io::Result<()> {
    use super::windows_no_reparse::reopen;
    let folder = parents.directory();
    if !super::windows_temporary::keeps_rights(folder)? {
        return Ok(());
    }
    let above = Descriptor::of(&reopen(folder, READ_CONTROL.0, SHARED)?)?;
    // Held for a rename, it shares nothing.
    let held = reopen(&item, FILE_READ_ATTRIBUTES.0, SHARED)?;
    drop(item);
    let mut failure = None;
    let mut open: Vec<Level> = Vec::new();
    open.extend(enter(
        &|it| reopen(&held, it, SHARED),
        &above,
        &mut failure,
    )?);
    while let Some(level) = open.last_mut() {
        let Some(name) = level.names.pop() else {
            open.pop();
            continue;
        };
        let entry = |it| super::windows_no_reparse::open_entry(&level.folder, &name, it, SHARED);
        match enter(&entry, &level.rights, &mut failure) {
            Ok(inside) => open.extend(inside),
            // Gone since it was listed.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    failure.map_or(Ok(()), Err)
}

/// The access entries of its own that only keep `item` from being listed, as Windows gives the
/// links it keeps for old programs; one after the other, None without any.
pub(super) fn closing_entries(item: &File) -> io::Result<Option<std::sync::Arc<[u8]>>> {
    let item = super::windows_no_reparse::reopen(item, READ_CONTROL.0, SHARED)?;
    let rights = Descriptor::of(&item)?;
    let Some(access) = rights.access()? else {
        return Ok(None);
    };
    let mut closing = Vec::new();
    for entry in Descriptor::entries(access)? {
        // SAFETY: an entry that denies has its mask after its header.
        let closes = unsafe {
            u32::from((*entry.cast::<ACE_HEADER>()).AceType) == ACCESS_DENIED_ACE_TYPE
                && (*entry.cast::<ACCESS_DENIED_ACE>()).Mask == FILE_LIST_DIRECTORY.0
        };
        if closes && !inherited(entry) {
            closing.extend_from_slice(unsafe { entry_bytes(entry) });
        }
    }
    Ok((!closing.is_empty()).then(|| closing.into()))
}

/// Puts `entries`, from `closing_entries`, before those of `item` alone.
pub(super) fn add_entries(item: &File, entries: &[u8]) -> io::Result<()> {
    let item = super::windows_no_reparse::reopen(item, RIGHTS, SHARED)?;
    let current = Descriptor::of(&item)?;
    let Some(access) = current.access()? else {
        return Err(io::Error::other("Nothing restricts the access to the item"));
    };
    let revision = unsafe { ACE_REVISION((*access).AclRevision.into()) };
    let size = usize::from(unsafe { (*access).AclSize }) + entries.len();
    let mut both = vec![0u32; size.div_ceil(4)];
    let list: *mut ACL = both.as_mut_ptr().cast();
    let mut rights = SECURITY_DESCRIPTOR::default();
    let rights = PSECURITY_DESCRIPTOR((&raw mut rights).cast());
    // SAFETY: `both`, `entries` and `current` outlive the calls that point into them.
    unsafe {
        InitializeAcl(list, (both.len() * 4) as u32, revision)?;
        let length = entries.len() as u32;
        AddAce(list, revision, u32::MAX, entries.as_ptr().cast(), length)?;
        for entry in Descriptor::entries(access)? {
            let bytes = entry_bytes(entry);
            AddAce(list, revision, u32::MAX, entry, bytes.len() as u32)?;
        }
        // SECURITY_DESCRIPTOR_REVISION.
        InitializeSecurityDescriptor(rights, 1)?;
        SetSecurityDescriptorDacl(rights, true, Some(list), false)?;
        if current.control()? & SE_DACL_AUTO_INHERITED.0 != 0 {
            let inherited = SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED;
            SetSecurityDescriptorControl(rights, inherited, inherited)?;
        }
        // It sets the item alone: what a link leads to is never reached.
        SetKernelObjectSecurity(
            HANDLE(item.as_raw_handle()),
            DACL_SECURITY_INFORMATION,
            rights,
        )?;
    }
    Ok(())
}

/// Gives `to` the rights of `from`, those of its own and those it inherited.
pub(super) fn copy(from: &File, to: &File) -> io::Result<()> {
    use super::windows_no_reparse::reopen;
    if !super::windows_temporary::keeps_rights(to)? {
        return Ok(());
    }
    let wanted = Descriptor::of(&reopen(from, READ_CONTROL.0, SHARED)?)?;
    let current = Descriptor::of(&reopen(to, READ_CONTROL.0, SHARED)?)?;
    let protected = |it: &Descriptor| Ok::<_, io::Error>(it.control()? & SE_DACL_PROTECTED.0 != 0);
    let closed = protected(&wanted)?;
    if wanted.same(&current)? && closed == protected(&current)? {
        return Ok(());
    }
    if wanted.control()? & SE_DACL_AUTO_INHERITED.0 != 0 {
        // Without the request, the system drops the mark of an inherited list.
        let inherited = SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED;
        unsafe { SetSecurityDescriptorControl(wanted.raw(), inherited, inherited) }?;
    }
    let inheritance = match closed {
        true => PROTECTED_DACL_SECURITY_INFORMATION,
        false => UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    let to = reopen(to, RIGHTS, SHARED)?;
    unsafe {
        SetKernelObjectSecurity(
            HANDLE(to.as_raw_handle()),
            DACL_SECURITY_INFORMATION | inheritance,
            wanted.raw(),
        )
    }?;
    Ok(())
}

/// `take` for the item that `open` opens with the access asked, if it has to change.
fn enter(
    open: &dyn Fn(u32) -> io::Result<File>,
    above: &Descriptor,
    failure: &mut Option<io::Error>,
) -> io::Result<Option<Level>> {
    let denied = |error: &io::Error| error.kind() == io::ErrorKind::PermissionDenied;
    let error = match open(RIGHTS) {
        Err(error) if denied(&error) => error,
        item => return take(&item?, above, failure),
    };
    let item = match open(READ_CONTROL.0 | FILE_READ_ATTRIBUTES.0) {
        // The bin lets the user do all with what takes its rights: this did not.
        Err(error) if denied(&error) => return Ok(None),
        item => item?,
    };
    let current = Descriptor::of(&item)?;
    let folder = item.metadata()?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let kept = current.control()? & SE_DACL_PROTECTED.0 != 0;
    if kept || current.below(above, folder)?.same(&current)? {
        return Ok(None);
    }
    Err(error)
}

/// A folder whose items take its rights.
struct Level {
    folder: File,
    rights: Descriptor,
    names: Vec<OsString>,
}

/// Gives `item` the rights it takes from those of its folder, `above`; a folder is returned for
/// what it holds.
fn take(
    item: &File,
    above: &Descriptor,
    failure: &mut Option<io::Error>,
) -> io::Result<Option<Level>> {
    let metadata = item.metadata()?;
    let current = Descriptor::of(item)?;
    if current.control()? & SE_DACL_PROTECTED.0 != 0 {
        return Ok(None);
    }
    // Listed with the rights it has now: the new ones may not let the user.
    let is = |attribute: FILE_FLAGS_AND_ATTRIBUTES| metadata.file_attributes() & attribute.0 != 0;
    let folder = is(FILE_ATTRIBUTE_DIRECTORY);
    let listed = (folder && !is(FILE_ATTRIBUTE_REPARSE_POINT))
        .then(|| -> io::Result<_> {
            let access = FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0;
            let folder = super::windows_no_reparse::reopen(item, access, SHARED)?;
            let mut names = Vec::new();
            super::windows_file_tree::enumerate(&folder, &mut |name| {
                names.push(name);
                Ok(())
            })?;
            Ok((folder, names))
        })
        .transpose();
    let rights = current.below(above, folder)?;
    if !rights.same(&current)? {
        unsafe {
            SetKernelObjectSecurity(
                HANDLE(item.as_raw_handle()),
                DACL_SECURITY_INFORMATION,
                rights.raw(),
            )
        }
        .map_err(io::Error::from)?;
    }
    match listed {
        Ok(listed) => Ok(listed.map(|(folder, names)| Level {
            folder,
            rights,
            names,
        })),
        Err(error) => {
            failure.get_or_insert(error);
            Ok(None)
        }
    }
}

/// A self-relative security descriptor, aligned: owner, group and access list.
struct Descriptor(Vec<u64>);

impl Descriptor {
    fn of(file: &File) -> io::Result<Self> {
        let wanted =
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let mut size = 512u32;
        loop {
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let room = (buffer.len() * 8) as u32;
            let read = unsafe {
                GetKernelObjectSecurity(
                    HANDLE(file.as_raw_handle()),
                    wanted.0,
                    Some(PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast())),
                    room,
                    &mut size,
                )
            };
            match read {
                Ok(()) => return Ok(Self(buffer)),
                Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn raw(&self) -> PSECURITY_DESCRIPTOR {
        PSECURITY_DESCRIPTOR(self.0.as_ptr().cast_mut().cast())
    }

    fn control(&self) -> io::Result<u16> {
        let (mut control, mut revision) = (0, 0);
        unsafe { GetSecurityDescriptorControl(self.raw(), &mut control, &mut revision) }?;
        Ok(control)
    }

    /// None where nothing restricts the access.
    fn access(&self) -> io::Result<Option<*const ACL>> {
        let (mut present, mut defaulted) = Default::default();
        let mut access: *mut ACL = std::ptr::null_mut();
        unsafe {
            GetSecurityDescriptorDacl(self.raw(), &mut present, &mut access, &mut defaulted)
        }?;
        Ok((present.as_bool() && !access.is_null()).then_some(access.cast_const()))
    }

    fn entries(access: *const ACL) -> io::Result<Vec<*mut c_void>> {
        let count = unsafe { (*access).AceCount };
        let entry = |index| {
            let mut entry = std::ptr::null_mut();
            unsafe { GetAce(access, u32::from(index), &mut entry) }?;
            Ok(entry)
        };
        (0..count).map(entry).collect()
    }

    /// Whether both give the same access, inherited alike.
    fn same(&self, other: &Self) -> io::Result<bool> {
        let bytes = |it: &Self| -> io::Result<Option<Vec<u8>>> {
            let Some(access) = it.access()? else {
                return Ok(None);
            };
            let mut bytes = Vec::new();
            for entry in Self::entries(access)? {
                bytes.extend_from_slice(unsafe { entry_bytes(entry) });
            }
            Ok(Some(bytes))
        };
        let inherits = |it: &Self| Ok::<_, io::Error>(it.control()? & SE_DACL_AUTO_INHERITED.0);
        Ok(bytes(self)? == bytes(other)? && inherits(self)? == inherits(other)?)
    }

    /// The entries of its own, then those that a folder with the rights `above` gives.
    fn below(&self, above: &Self, folder: bool) -> io::Result<Self> {
        let Some(access) = self.access()? else {
            return Err(io::Error::other("Nothing restricts the access to the item"));
        };
        let (size, revision) = unsafe {
            (
                (*access).AclSize,
                ACE_REVISION((*access).AclRevision.into()),
            )
        };
        let mut own = vec![0u32; usize::from(size).div_ceil(4)];
        let list: *mut ACL = own.as_mut_ptr().cast();
        unsafe { InitializeAcl(list, (own.len() * 4) as u32, revision) }?;
        for entry in Self::entries(access)? {
            let bytes = unsafe { entry_bytes(entry) };
            if !inherited(entry) {
                unsafe { AddAce(list, revision, u32::MAX, entry, bytes.len() as u32) }?;
            }
        }
        let (mut owner, mut group) = (PSID::default(), PSID::default());
        let mut defaulted = Default::default();
        let mut creator = SECURITY_DESCRIPTOR::default();
        let creator = PSECURITY_DESCRIPTOR((&raw mut creator).cast());
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ.0,
            GenericWrite: FILE_GENERIC_WRITE.0,
            GenericExecute: FILE_GENERIC_EXECUTE.0,
            GenericAll: FILE_ALL_ACCESS.0,
        };
        let mut made = Made::default();
        // SAFETY: `own`, `self` and `above` outlive the calls that point into them.
        let made = unsafe {
            GetSecurityDescriptorOwner(self.raw(), &mut owner, &mut defaulted)?;
            GetSecurityDescriptorGroup(self.raw(), &mut group, &mut defaulted)?;
            // SECURITY_DESCRIPTOR_REVISION.
            InitializeSecurityDescriptor(creator, 1)?;
            SetSecurityDescriptorOwner(creator, Some(owner), false)?;
            SetSecurityDescriptorGroup(creator, Some(group), false)?;
            SetSecurityDescriptorDacl(creator, true, Some(list), false)?;
            CreatePrivateObjectSecurityEx(
                Some(above.raw()),
                Some(creator),
                &mut made.0,
                None,
                folder,
                SEF_DACL_AUTO_INHERIT | SEF_AVOID_OWNER_CHECK | SEF_AVOID_PRIVILEGE_CHECK,
                None,
                &mapping,
            )?;
            // Without the request, the system drops the mark of an inherited list.
            let inherited = SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED;
            SetSecurityDescriptorControl(made.0, inherited, inherited)?;
            let size = GetSecurityDescriptorLength(made.0) as usize;
            let mut copy = vec![0u64; size.div_ceil(8)];
            std::ptr::copy_nonoverlapping(made.0 .0.cast::<u8>(), copy.as_mut_ptr().cast(), size);
            Self(copy)
        };
        // An item closed to everybody is no better.
        match made.access()? {
            Some(access) if unsafe { (*access).AceCount } == 0 => {
                Err(io::Error::other("The folder gives no rights to its items"))
            }
            _ => Ok(made),
        }
    }
}

#[derive(Default)]
struct Made(PSECURITY_DESCRIPTOR);

impl Drop for Made {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DestroyPrivateObjectSecurity(&self.0) };
        }
    }
}

/// Whether an entry of a valid access list comes from the folder.
fn inherited(entry: *const c_void) -> bool {
    let flags = unsafe { (*entry.cast::<ACE_HEADER>()).AceFlags };
    flags & INHERITED_ACE.0 as u8 != 0
}

/// # Safety
/// `entry` belongs to a valid access list, which outlives the result.
unsafe fn entry_bytes<'a>(entry: *const c_void) -> &'a [u8] {
    let size = (*entry.cast::<ACE_HEADER>()).AceSize;
    std::slice::from_raw_parts(entry.cast(), size.into())
}

#[cfg(test)]
#[path = "windows_inherited_rights/tests/bin.rs"]
mod tests;
