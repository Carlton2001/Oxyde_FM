//! Atomic native namespace lookup: refuse reparse points in every component, but for a file
//! whose content a driver or its server gives.
use std::{
    ffi::{c_void, OsStr},
    fs::File,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
};

mod mounted;
pub(super) use mounted::volume_path;

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: *mut c_void,
    name: *mut UnicodeString,
    attributes: u32,
    security: *mut c_void,
    qos: *mut c_void,
}
#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateFile(
        file: *mut *mut c_void,
        access: u32,
        attributes: *const ObjectAttributes,
        status: *mut IoStatusBlock,
        allocation: *const i64,
        file_attributes: u32,
        sharing: u32,
        disposition: u32,
        options: u32,
        ea: *const c_void,
        ea_length: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}
pub(super) fn open(
    path: &Path,
    directory: bool,
    access: u32,
    sharing: u32,
    disposition: u32,
) -> io::Result<File> {
    // `absolute` refuses a NUL left over.
    let absolute = std::path::absolute(crate::utils::path_text::decoded(path))?;
    match open_absolute(&absolute, directory, access, sharing, disposition) {
        Err(error) if refuses_reparse(&error) => match mounted::rebase(&absolute) {
            Some(rebased) => open_absolute(&rebased, directory, access, sharing, disposition),
            None => Err(error),
        },
        result => result,
    }
}

fn refuses_reparse(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_REPARSE_POINT_ENCOUNTERED)
        || error
            .get_ref()
            .is_some_and(|inner| inner.to_string() == REPARSE_OBJECT_REFUSED)
}

const REPARSE_OBJECT_REFUSED: &str = "Native lookup refuses a reparse object";

fn open_absolute(
    absolute: &Path,
    directory: bool,
    access: u32,
    sharing: u32,
    disposition: u32,
) -> io::Result<File> {
    // Windows 10 walks from the volume root directly, and so does a kernel
    // without OBJ_DONT_REPARSE, whose lookups must stay single components.
    if matches!(kernel(), Kernel::DriveLinksRefused | Kernel::NoDontReparse) {
        return open_by_components(absolute, directory, access, sharing, disposition);
    }
    // One native lookup elsewhere. Even where `\??\C:` is accepted (Windows 11),
    // other links can be refused (`\??\UNC`, mapped drives): a refusal may be
    // such a link or a real reparse point, and the walk decides.
    match open_name(
        native_name(absolute),
        std::ptr::null_mut(),
        Some(directory),
        access,
        sharing,
        disposition,
        true,
    ) {
        Err(error) if error.raw_os_error() == Some(ERROR_REPARSE_POINT_ENCOUNTERED) => {
            open_by_components(absolute, directory, access, sharing, disposition)
        }
        result => result,
    }
}

/// What a native lookup makes of a reparse point.
#[derive(Clone, Copy, PartialEq)]
enum Lookup {
    /// Refused in every component; opened itself when last.
    NoReparse,
    /// Opened itself.
    Object,
    /// Left to its driver, which gives the content.
    Served,
}

const ERROR_REPARSE_POINT_ENCOUNTERED: i32 = 4395;
const ERROR_INVALID_PARAMETER: i32 = 87;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kernel {
    /// Windows 11: `\??\C:` resolves under OBJ_DONT_REPARSE.
    DriveLinksAccepted,
    /// Windows 10 refuses the `\??\C:` object manager link under OBJ_DONT_REPARSE.
    DriveLinksRefused,
    /// Kernels older than OBJ_DONT_REPARSE reject the unknown attribute.
    NoDontReparse,
    Unknown,
}

/// A volume root is never a reparse point, so the lookup of the system
/// drive's root tells the kernel's behavior, probed once per process.
fn kernel() -> Kernel {
    static KERNEL: std::sync::OnceLock<Kernel> = std::sync::OnceLock::new();
    *KERNEL.get_or_init(|| {
        let drive = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
        let mut root = std::ffi::OsString::from(&drive);
        root.push("\\");
        let root = std::path::PathBuf::from(root);
        // FILE_READ_ATTRIBUTES, all sharing, FILE_OPEN.
        match create_file(
            native_name(&root),
            std::ptr::null_mut(),
            Some(true),
            0x80,
            7,
            1,
            Lookup::NoReparse,
            0x80,
        ) {
            Ok(_) => Kernel::DriveLinksAccepted,
            Err(error) => match error.raw_os_error() {
                Some(ERROR_REPARSE_POINT_ENCOUNTERED) => Kernel::DriveLinksRefused,
                Some(ERROR_INVALID_PARAMETER) => Kernel::NoDontReparse,
                _ => Kernel::Unknown,
            },
        }
    })
}

/// Opens the volume root alone, then refuses reparse points component by
/// component below it.
fn open_by_components(
    absolute: &Path,
    directory: bool,
    access: u32,
    sharing: u32,
    disposition: u32,
) -> io::Result<File> {
    let mut root = std::path::PathBuf::new();
    let mut names = Vec::new();
    for component in absolute.components() {
        match component {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                root.push(component.as_os_str())
            }
            std::path::Component::Normal(name) => names.push(name),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Native path is not normalized",
                ))
            }
        }
    }
    let Some((last, parents)) = names.split_last() else {
        return open_name(
            native_name(&root),
            std::ptr::null_mut(),
            Some(directory),
            access,
            sharing,
            disposition,
            false,
        );
    };
    // FILE_TRAVERSE | FILE_READ_ATTRIBUTES, all sharing. A network server
    // refuses any open of a folder the user may only traverse: the walk then
    // resumes below it from the full name, which the server resolves itself.
    // A local volume keeps refusing, and an object reached by its full name
    // is still refused when it is itself a reparse point.
    let network = std::cell::OnceCell::new();
    let denied = |error: &io::Error| {
        error.kind() == io::ErrorKind::PermissionDenied
            && *network.get_or_init(|| super::hardware::is_network_path(absolute))
    };
    let mut prefix = root.clone();
    let mut parent = match open_name(
        native_name(&root),
        std::ptr::null_mut(),
        Some(true),
        0x20 | 0x80,
        7,
        1,
        false,
    ) {
        Err(error) if denied(&error) => None,
        result => Some(result?),
    };
    for name in parents {
        prefix.push(name);
        parent = match match &parent {
            Some(parent) => open_relative(parent, name, true, 0x20 | 0x80, 7, 1),
            None => open_full_name(&prefix, true, 0x20 | 0x80, 7, 1),
        } {
            Err(error) if denied(&error) => None,
            result => Some(result?),
        };
    }
    match parent {
        Some(parent) => open_relative(&parent, last, directory, access, sharing, disposition),
        None => open_full_name(absolute, directory, access, sharing, disposition),
    }
}

/// Below a network folder that cannot be opened: the server resolves the path, and
/// only the object reached is checked.
fn open_full_name(
    path: &Path,
    directory: bool,
    access: u32,
    sharing: u32,
    disposition: u32,
) -> io::Result<File> {
    let file = open_name(
        native_name(path),
        std::ptr::null_mut(),
        Some(directory),
        access,
        sharing,
        disposition,
        false,
    )?;
    if attributes(&file)? & 0x400 != 0 {
        return Err(io::Error::other(REPARSE_OBJECT_REFUSED));
    }
    Ok(file)
}

/// The attributes of an open object alone. On a share they come with its opening, where
/// `File::metadata` asks the server twice more, for the volume and the whole description.
pub(super) fn attributes(file: &File) -> io::Result<u32> {
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_TAG_INFO,
    };
    let mut found = FILE_ATTRIBUTE_TAG_INFO::default();
    let read = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            std::ptr::from_mut(&mut found).cast(),
            std::mem::size_of_val(&found) as u32,
        )
    };
    match read {
        Ok(()) => Ok(found.FileAttributes),
        // Some redirectors do not know this question.
        Err(_) => Ok(file.metadata()?.file_attributes()),
    }
}

fn native_name(path: &Path) -> Vec<u16> {
    let dos: Vec<u16> = path.as_os_str().encode_wide().collect();
    let prefix: Vec<u16> = "\\??\\".encode_utf16().collect();
    let extended: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    let unc: Vec<u16> = "\\\\".encode_utf16().collect();
    let mut name = prefix;
    if dos.starts_with(&extended) {
        name.extend_from_slice(&dos[4..]);
    } else if dos.starts_with(&unc) {
        name.extend("UNC\\".encode_utf16());
        name.extend_from_slice(&dos[2..]);
    } else {
        name.extend(dos);
    }
    name
}

pub(super) fn leaf_name(leaf: &OsStr) -> io::Result<Vec<u16>> {
    let name: Vec<u16> = leaf.encode_wide().collect();
    if name.is_empty()
        || name == [46]
        || name == [46, 46]
        || name.iter().any(|c| [0, 47, 92, 58].contains(c))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Operation requires a single file name",
        ));
    }
    Ok(name)
}

pub(super) fn open_relative(
    parent: &File,
    leaf: &OsStr,
    directory: bool,
    access: u32,
    sharing: u32,
    disposition: u32,
) -> io::Result<File> {
    let name = leaf_name(leaf)?;
    let opened = open_name(
        name.clone(),
        parent.as_raw_handle(),
        Some(directory),
        access,
        sharing,
        disposition,
        true,
    );
    match opened {
        // FILE_OPEN.
        Err(error) if !directory && disposition == 1 && refuses_reparse(&error) => {
            open_served(parent, name, access, sharing)?.ok_or(error)
        }
        result => result,
    }
}

/// A file whose content a driver or its server gives (deduplicated, kept elsewhere) leads
/// nowhere: it is opened through that driver, which its bare object would not ask. None for any
/// other reparse point. Without the driver, the system answers `ERROR_CANT_ACCESS_FILE`.
fn open_served(
    parent: &File,
    name: Vec<u16>,
    access: u32,
    sharing: u32,
) -> io::Result<Option<File>> {
    let root = parent.as_raw_handle();
    // FILE_READ_ATTRIBUTES, all sharing, FILE_OPEN.
    let found = open_name(name.clone(), root, None, 0x80, 7, 1, false)?;
    if !super::windows_links::is_served(&found) {
        return Ok(None);
    }
    let lookup = Lookup::Served;
    let (file, _) = create_file(name, root, Some(false), access, sharing, 1, lookup, 0x80)?;
    // Another object may have taken the name meanwhile, a link too, which was then followed.
    let identity = super::windows_archive_source::identity;
    Ok((identity(&file)? == identity(&found)?).then_some(file))
}

/// The sole allowed alternate-stream name is supplied by the parent, never IPC.
pub(super) fn open_provenance_stream(parent: &File, leaf: &OsStr) -> io::Result<File> {
    let mut name = leaf_name(leaf)?;
    name.extend(":Zone.Identifier".encode_utf16());
    open_name(
        name,
        parent.as_raw_handle(),
        Some(false),
        windows::Win32::Foundation::GENERIC_READ.0 | windows::Win32::Foundation::GENERIC_WRITE.0,
        7,
        3,
        true,
    ) // all sharing; FILE_OPEN_IF: overwriting here would already move the file's date.
}
pub(super) fn read_provenance_stream(parent: &File, leaf: &OsStr) -> io::Result<File> {
    let mut name = leaf_name(leaf)?;
    name.extend(":Zone.Identifier".encode_utf16());
    open_name(
        name,
        parent.as_raw_handle(),
        Some(false),
        windows::Win32::Foundation::GENERIC_READ.0,
        7,
        1,
        true,
    )
}

/// A stream of `file`, named as the system lists it, whatever the file is called now.
pub(super) fn open_stream(
    file: &File,
    name: &[u16],
    access: u32,
    disposition: u32,
) -> io::Result<File> {
    let root = file.as_raw_handle();
    // All sharing: the handle of the file already says what others may do.
    let directory = Some(false);
    open_name(
        name.to_vec(),
        root,
        directory,
        access,
        7,
        disposition,
        false,
    )
}

/// Exclusively create one child of an already retained directory.
pub(super) fn create_relative(
    parent: &File,
    leaf: &OsStr,
    directory: bool,
    access: u32,
    sharing: u32,
    attributes: u32,
) -> io::Result<File> {
    open_name_with_attributes(
        leaf_name(leaf)?,
        parent.as_raw_handle(),
        Some(directory),
        access,
        sharing,
        2, // FILE_CREATE: never open or replace an existing object.
        true,
        attributes,
    )
    .map(|(file, _created)| file)
}

pub(super) fn ensure_directory_relative(parent: &File, leaf: &OsStr) -> io::Result<(File, bool)> {
    open_name_with_attributes(
        leaf_name(leaf)?,
        parent.as_raw_handle(),
        Some(true),
        windows::Win32::Foundation::GENERIC_READ.0,
        3, // FILE_SHARE_READ | FILE_SHARE_WRITE; deny parent replacement.
        3, // FILE_OPEN_IF; return whether this call actually created the child.
        true,
        0x80,
    )
}

/// A single child of a retained parent; OPEN_REPARSE_POINT opens the link itself.
pub(super) fn open_entry(
    parent: &File,
    leaf: &OsStr,
    access: u32,
    sharing: u32,
) -> io::Result<File> {
    open_name(
        leaf_name(leaf)?,
        parent.as_raw_handle(),
        None,
        access,
        sharing,
        1,
        false,
    )
}

/// Another handle to the object `file` holds, whatever its name is now.
pub(super) fn reopen(file: &File, access: u32, sharing: u32) -> io::Result<File> {
    open_name(
        Vec::new(),
        file.as_raw_handle(),
        None,
        access,
        sharing,
        1,
        false,
    )
}

fn open_name(
    name: Vec<u16>,
    root: *mut c_void,
    directory: Option<bool>,
    access: u32,
    sharing: u32,
    disposition: u32,
    reject_reparse: bool,
) -> io::Result<File> {
    open_name_with_attributes(
        name,
        root,
        directory,
        access,
        sharing,
        disposition,
        reject_reparse,
        0x80,
    )
    .map(|(file, _created)| file)
}

#[allow(clippy::too_many_arguments)]
fn open_name_with_attributes(
    name: Vec<u16>,
    root: *mut c_void,
    directory: Option<bool>,
    access: u32,
    sharing: u32,
    disposition: u32,
    reject_reparse: bool,
    file_attributes: u32,
) -> io::Result<(File, bool)> {
    // Without OBJ_DONT_REPARSE, `open` only looks up single components below
    // a retained parent: OPEN_REPARSE_POINT and the check below then refuse
    // the same objects.
    let lookup = match reject_reparse && kernel() != Kernel::NoDontReparse {
        true => Lookup::NoReparse,
        false => Lookup::Object,
    };
    let open = |disposition| {
        create_file(
            name.clone(),
            root,
            directory,
            access,
            sharing,
            disposition,
            lookup,
            file_attributes,
        )
    };
    let (mut file, created) = open(disposition)?;
    if created && directory == Some(true) && super::windows_copy_flush::on_wsl(&file) {
        // The handle that makes a folder in WSL stands for its parent: the identity recorded
        // for Undo would be the parent's, and a removal answers "not empty".
        drop(file);
        file = open(1)?.0; // FILE_OPEN
    }
    // OPEN_REPARSE_POINT can return a final reparse object without following it.
    // Refuse that object too, including directories opened with FILE_OPEN_IF.
    if reject_reparse && attributes(&file)? & 0x400 != 0 {
        return Err(io::Error::other(REPARSE_OBJECT_REFUSED));
    }
    Ok((file, created))
}

/// Whether the object of this name is removed, but still held by a program.
pub(super) fn awaits_removal(parent: &File, path: &Path) -> bool {
    const STATUS_DELETE_PENDING: u32 = 0xC000_0056;
    let Some(Ok(name)) = path.file_name().map(leaf_name) else {
        return false;
    };
    // FILE_READ_ATTRIBUTES, all sharing, FILE_OPEN.
    let root = parent.as_raw_handle();
    let opened = native_create(name, root, None, 0x80, 7, 1, Lookup::Object, 0x80);
    matches!(opened, Ok(Err(status)) if status as u32 == STATUS_DELETE_PENDING)
}

#[allow(clippy::too_many_arguments)]
fn create_file(
    name: Vec<u16>,
    root: *mut c_void,
    directory: Option<bool>,
    access: u32,
    sharing: u32,
    disposition: u32,
    lookup: Lookup,
    file_attributes: u32,
) -> io::Result<(File, bool)> {
    native_create(
        name,
        root,
        directory,
        access,
        sharing,
        disposition,
        lookup,
        file_attributes,
    )?
    .map_err(|status| io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(status) } as i32))
}

/// The status when the system refuses, more precise than the error it stands for.
#[allow(clippy::too_many_arguments)]
fn native_create(
    mut name: Vec<u16>,
    root: *mut c_void,
    directory: Option<bool>,
    access: u32,
    sharing: u32,
    disposition: u32,
    lookup: Lookup,
    file_attributes: u32,
) -> io::Result<Result<(File, bool), i32>> {
    if name.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Native path contains NUL",
        ));
    }
    let length = u16::try_from(
        name.len()
            .checked_mul(2)
            .ok_or_else(|| io::Error::other("Native path is too long"))?,
    )
    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Native path is too long"))?;
    let mut unicode = UnicodeString {
        length,
        maximum_length: length,
        buffer: name.as_mut_ptr(),
    };
    let attributes = ObjectAttributes {
        length: std::mem::size_of::<ObjectAttributes>() as u32,
        root,
        name: &mut unicode,
        // OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE, checked during native lookup.
        attributes: match lookup {
            Lookup::NoReparse => 0x40 | 0x1000,
            Lookup::Object | Lookup::Served => 0x40,
        },
        security: std::ptr::null_mut(),
        qos: std::ptr::null_mut(),
    };
    let mut status = IoStatusBlock {
        status: 0,
        information: 0,
    };
    let mut handle = std::ptr::null_mut();
    // FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_FOR_BACKUP_INTENT |
    // FILE_OPEN_REPARSE_POINT | FILE_DIRECTORY_FILE / FILE_NON_DIRECTORY_FILE.
    let options =
        0x20 | match lookup {
            Lookup::NoReparse | Lookup::Object => 0x200000,
            Lookup::Served => 0,
        } | match directory {
            Some(true) => 0x4000 | 1,
            Some(false) => 0x40,
            None => 0x4000,
        };
    // All pointers refer to live, correctly aligned buffers. Synchronous access
    // returns an owned handle; only successful NTSTATUS transfers ownership.
    let result = unsafe {
        NtCreateFile(
            &mut handle,
            access | 0x00100000,
            &attributes,
            &mut status,
            std::ptr::null(),
            file_attributes,
            sharing,
            disposition,
            options,
            std::ptr::null(),
            0,
        )
    };
    if result < 0 {
        return Ok(Err(result));
    }
    let file = unsafe { File::from_raw_handle(handle) };
    Ok(Ok((file, status.information == 2))) // FILE_CREATED, from this native call.
}

#[cfg(test)]
#[path = "windows_no_reparse/tests/drive_paths.rs"]
mod tests;

#[cfg(test)]
#[path = "windows_no_reparse/tests/attributes.rs"]
mod attributes_tests;
