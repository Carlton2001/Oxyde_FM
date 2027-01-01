use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::io::FromRawHandle;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CopyFileExW, FlushFileBuffers, ReOpenFile, ReadFile, COPYPROGRESSROUTINE_PROGRESS,
    COPY_FILE_COPY_SYMLINK, COPY_FILE_FAIL_IF_EXISTS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    LPPROGRESS_ROUTINE_CALLBACK_REASON, PROGRESS_CONTINUE, PROGRESS_STOP, VOLUME_NAME_NT,
};

use crate::systems::copy_durability;

fn io_error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32)
}
struct Context<'a> {
    /// The verified source, when the caller holds it.
    held: Option<&'a File>,
    created: &'a mut dyn FnMut(&File) -> io::Result<()>,
    captured: bool,
    written: &'a mut dyn FnMut(&File, u64, u64),
    progress: &'a mut dyn FnMut(u64) -> io::Result<()>,
    main_bytes: u64,
    /// The main stream's writer once all its bytes are written, while no other
    /// stream has started: kept to finish the file if a secondary stream is refused.
    main_written: Option<File>,
    secondary_started: bool,
    error: Option<io::Error>,
    /// The main stream's length at its last windowed flush.
    flushed_at: u64,
    /// Windowed flushes of a large main stream, started at its first window.
    flusher: Option<super::windows_copy_flush::Flusher>,
}
unsafe extern "system" fn callback(
    _total: i64,
    _copied: i64,
    stream_size: i64,
    stream_copied: i64,
    stream: u32,
    _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    source: HANDLE,
    destination: HANDLE,
    data: *const std::ffi::c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // CopyFileEx is synchronous; this exclusive context outlives every callback.
    let context = unsafe { &mut *data.cast_mut().cast::<Context<'_>>() };
    if context.error.is_some() {
        return PROGRESS_STOP;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !context.captured {
            // Borrow the native handle only during this callback. The observer
            // may duplicate it, but the OS copy remains its sole original owner.
            let borrowed =
                std::mem::ManuallyDrop::new(unsafe { File::from_raw_handle(destination.0) });
            (context.created)(&borrowed)?;
            context.captured = true;
            // CopyFileEx opens the source by its name: it must be the verified file.
            if let Some(held) = context.held {
                let opened =
                    std::mem::ManuallyDrop::new(unsafe { File::from_raw_handle(source.0) });
                verify_source(held, &opened)?;
            }
        }
        if stream == 1 {
            context.main_bytes = stream_copied.max(0) as u64;
        } else {
            context.secondary_started = true;
        }
        (context.progress)(context.main_bytes)?;
        if stream == 1 && context.main_written.is_none() {
            let borrowed =
                std::mem::ManuallyDrop::new(unsafe { File::from_raw_handle(destination.0) });
            // Its verification may read what is written; the whole stream is reported
            // before the final flush. A large one is flushed by windows meanwhile.
            (context.written)(&borrowed, context.main_bytes, stream_size.max(0) as u64);
            if stream_copied < stream_size
                && stream_size as u64 >= super::windows_copy_flush::WINDOWED_MIN
                && context.main_bytes - context.flushed_at >= super::windows_copy_flush::WINDOW
            {
                context.flushed_at = context.main_bytes;
                if context.flusher.is_none() {
                    context.flusher = Some(super::windows_copy_flush::Flusher::new(
                        borrowed.try_clone()?,
                    )?);
                }
                if let Some(flusher) = context.flusher.as_mut() {
                    flusher.flush()?;
                }
            }
        }
        // Flush each completed stream while the native write handle is still
        // open, before CopyFileEx applies the final dates and readonly attribute.
        if stream_copied == stream_size {
            let _writing =
                crate::systems::copy_stages::enter(crate::systems::copy_stages::CopyStage::Writing);
            if let Some(flusher) = context.flusher.as_mut() {
                flusher.wait()?;
            }
            let _timer = crate::systems::copy_diagnostics::Timer::start(
                crate::systems::copy_diagnostics::Phase::Flush,
            );
            let writer =
                std::mem::ManuallyDrop::new(unsafe { File::from_raw_handle(destination.0) });
            // In a batch, only the flush of the device's own cache is shared. A large
            // file, flushed by windows, ends its own.
            if context.flusher.is_none()
                && copy_durability::deferred()
                && writer_verifies(&writer)
                && super::windows_copy_flush::shares_device_flush(&writer)
                && super::windows_copy_flush::write_out(&writer)
            {
                copy_durability::leave();
            } else {
                unsafe { FlushFileBuffers(destination) }.map_err(io_error)?;
            }
            if stream == 1 && context.main_written.is_none() {
                let borrowed =
                    std::mem::ManuallyDrop::new(unsafe { File::from_raw_handle(destination.0) });
                context.main_written = Some(borrowed.try_clone()?);
            }
        }
        Ok::<_, io::Error>(())
    }));
    match result {
        Ok(Ok(())) => PROGRESS_CONTINUE,
        Ok(Err(error)) => {
            context.error = Some(error);
            PROGRESS_STOP
        }
        Err(_) => {
            context.error = Some(io::Error::other("Copy progress callback panicked"));
            PROGRESS_STOP
        }
    }
}
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut result: Vec<_> = path.as_os_str().encode_wide().collect();
    if result.contains(&0) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Copy path contains NUL",
        ));
    }
    result.push(0);
    Ok(result)
}
/// The file CopyFileEx opened by name is the one the caller verified and holds. A volume
/// that identifies files by path proves nothing more than the name already did.
fn verify_source(held: &File, opened: &File) -> io::Result<()> {
    let expected = super::windows_archive_source::identity(held)?;
    if expected.is_path() || expected == super::windows_archive_source::identity(opened)? {
        return Ok(());
    }
    Err(io::Error::other(
        "Copy source changed while it was being opened",
    ))
}

/// Whether a program holds `file` open or mapped to write to it: an open that denies
/// writers is then refused.
pub(super) fn open_for_writing(file: &File) -> bool {
    use std::os::windows::io::{AsRawHandle, OwnedHandle};
    match unsafe {
        ReOpenFile(
            HANDLE(file.as_raw_handle()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            Default::default(),
        )
    } {
        Ok(handle) => {
            drop(unsafe { OwnedHandle::from_raw_handle(handle.0) });
            false
        }
        Err(error) => error.code() == ERROR_SHARING_VIOLATION.to_hresult(),
    }
}

/// The output CopyFileEx created by path lies in the held parent: an empty parent
/// may have become a junction between the caller's check and the creation.
pub(super) fn verify_child(parent: &File, file: &File, path: &Path) -> io::Result<()> {
    // The volume's own names answer without asking the mount manager for a drive letter.
    let native = |file: &File| super::windows_final_path::final_name(file, VOLUME_NAME_NT);
    if let (Ok(folder), Ok(output)) = (native(parent), native(file)) {
        if Path::new(&output).parent() == Some(Path::new(&folder)) {
            return Ok(());
        }
    }
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::other("Copy destination has no parent"))?;
    let expected = super::windows_final_path::of_handle(parent, folder)?;
    let actual = super::windows_final_path::of_handle(file, path)?;
    if actual.parent() != Some(expected.as_path()) {
        return Err(io::Error::other(format!(
            "Copy output was created outside its folder: {}",
            actual.display()
        )));
    }
    Ok(())
}

#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}
#[repr(C)]
#[derive(Default)]
struct ObjectBasicInformation {
    attributes: u32,
    granted_access: u32,
    reserved: [u32; 12],
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryObject(
        handle: *mut std::ffi::c_void,
        class: u32,
        information: *mut ObjectBasicInformation,
        length: u32,
        returned: *mut u32,
    ) -> i32;
    fn NtQueryInformationFile(
        handle: *mut std::ffi::c_void,
        status: *mut IoStatusBlock,
        information: *mut u32,
        length: u32,
        class: u32,
    ) -> i32;
}

/// The rights `handle` was opened with; none when the system does not tell.
fn granted_access(handle: &File) -> u32 {
    use std::os::windows::io::AsRawHandle;
    let mut basic = ObjectBasicInformation::default();
    // ObjectBasicInformation.
    let result = unsafe {
        NtQueryObject(
            handle.as_raw_handle(),
            0,
            &mut basic,
            std::mem::size_of::<ObjectBasicInformation>() as u32,
            std::ptr::null_mut(),
        )
    };
    if result >= 0 {
        basic.granted_access
    } else {
        0
    }
}

/// Whether `handle` may write its file: Windows flushes through no other.
pub(super) fn writes(handle: &File) -> bool {
    const FILE_WRITE_DATA: u32 = 0x2;
    const FILE_APPEND_DATA: u32 = 0x4;
    granted_access(handle) & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0
}

/// The creation handle CopyFileEx passes to its callback reads the output and shares
/// nothing, not even reading (measured on NTFS): verification reads through it rather
/// than reopen a file just written, which waits for the antivirus scan. Its I/O is
/// asynchronous, read by position only; an unbuffered one would need aligned reads.
pub(super) fn writer_verifies(writer: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    const FILE_READ_DATA: u32 = 0x1;
    const FILE_NO_INTERMEDIATE_BUFFERING: u32 = 0x8;
    let handle = writer.as_raw_handle();
    let mut status = IoStatusBlock {
        status: 0,
        information: 0,
    };
    let mut mode = 0u32;
    // FileModeInformation.
    granted_access(writer) & FILE_READ_DATA != 0
        && unsafe { NtQueryInformationFile(handle, &mut status, &mut mode, 4, 16) } >= 0
        && mode & FILE_NO_INTERMEDIATE_BUFFERING == 0
}

/// Reads by position through an event of its own: the creation handle is
/// asynchronous, and an early verification reads it while CopyFileEx flushes it.
/// Waiting on the handle itself, as std does, could wake on the copy's own I/O.
pub(super) fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{ERROR_HANDLE_EOF, ERROR_IO_PENDING};
    use windows::Win32::System::Threading::CreateEventW;
    use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(io_error)?;
    let _event = unsafe { OwnedHandle::from_raw_handle(event.0) };
    let mut overlapped = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    overlapped.Anonymous.Anonymous.Offset = offset as u32;
    overlapped.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
    let handle = HANDLE(file.as_raw_handle());
    let length = buffer.len().min(u32::MAX as usize);
    let eof = |error: &windows::core::Error| error.code() == ERROR_HANDLE_EOF.to_hresult();
    match unsafe {
        ReadFile(
            handle,
            Some(&mut buffer[..length]),
            None,
            Some(&mut overlapped),
        )
    } {
        Ok(()) => {}
        Err(error) if error.code() == ERROR_IO_PENDING.to_hresult() => {}
        Err(error) if eof(&error) => return Ok(0),
        Err(error) => return Err(io_error(error)),
    }
    let mut read = 0;
    match unsafe { GetOverlappedResult(handle, &overlapped, &mut read, true) } {
        Ok(()) => Ok(read as usize),
        Err(error) if eof(&error) => Ok(0),
        Err(error) => Err(io_error(error)),
    }
}

/// A `\\?\` path was resolved while its folders were being held: their names have not
/// changed since. Any other is resolved here, which also lifts the length limit.
fn resolved(path: &Path) -> io::Result<std::borrow::Cow<'_, Path>> {
    use std::path::{Component, Prefix::*};
    match path.components().next() {
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), VerbatimDisk(_) | VerbatimUNC(..)) =>
        {
            Ok(path.into())
        }
        _ => Ok(super::windows_final_path::canonicalize(path)?.into()),
    }
}

pub(super) fn copy(
    source: &Path,
    destination: &Path,
    held_source: Option<&std::fs::File>,
    destination_parent: &std::fs::File,
    created: &mut dyn FnMut(&File) -> io::Result<()>,
    written: &mut dyn FnMut(&File, u64, u64),
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    // A held source comes with its parents, held by the caller: opening the whole chain
    // again for each file cost more than copying a small one.
    let _source_parents = match held_source {
        Some(_) => None,
        None => Some(crate::systems::path_parents::HeldParents::new(source)?),
    };
    // The caller holds this directory and its parent chain. Reopening them
    // without FILE_SHARE_DELETE would conflict with those handles.
    let metadata = destination_parent.metadata()?;
    if !metadata.is_dir() || super::platform().file_attributes(&metadata, "").2 {
        return Err(io::Error::other(
            "Copy destination parent is not an ordinary directory",
        ));
    }
    // Read access suffices for Copy. Deny source deletion during the
    // native call without requiring DELETE access from the source's ACL.
    let source_guard = if held_source.is_none() {
        Some(
            OpenOptions::new()
                .access_mode(super::windows_source_selection::READ_CONTENTS)
                .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(source)?,
        )
    } else {
        None
    };
    let source_file = held_source
        .or(source_guard.as_ref())
        .expect("copy source is held");
    let metadata = source_file.metadata()?;
    if !super::platform().is_ordinary_file(source_file, &metadata) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Copy source is not an ordinary file",
        ));
    }
    let source = wide(&resolved(source)?)?;
    let name = destination
        .file_name()
        .ok_or_else(|| io::Error::other("Copy destination has no name"))?;
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("Copy destination has no parent"))?;
    let destination = resolved(parent)?.join(name);
    let target = wide(&destination)?;
    let mut context = Context {
        held: held_source,
        created,
        captured: false,
        written,
        progress,
        main_bytes: 0,
        main_written: None,
        secondary_started: false,
        error: None,
        flushed_at: 0,
        flusher: None,
    };
    let result = unsafe {
        CopyFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(target.as_ptr()),
            Some(callback),
            Some((&mut context as *mut Context<'_>).cast()),
            None,
            // Also reject a pre-existing dangling destination symlink, rather
            // than creating its target. A newly substituted source symlink is
            // copied itself and then rejected by the output's native lookup.
            COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK,
        )
    }
    .map_err(io_error);
    if let Some(error) = context.error {
        return Err(error);
    }
    match (result, context.main_written) {
        // A drop folder lets its user create a file but not open it again to add
        // an alternate stream, such as the Mark of the Web: Explorer keeps the
        // file without it. The dates and attributes CopyFileEx would have applied
        // last are set through the main stream's writer.
        (Err(error), Some(written))
            if error.kind() == ErrorKind::PermissionDenied
                && !context.secondary_started
                && context.main_bytes == metadata.len() =>
        {
            log::warn!(
                "Alternate streams not copied to {}: {error}",
                destination.display()
            );
            finish_without_streams(&written, &metadata)
        }
        (result, _) => result,
    }
}

fn finish_without_streams(written: &File, source: &std::fs::Metadata) -> io::Result<()> {
    use std::os::windows::fs::FileTimesExt;
    let times = std::fs::FileTimes::new()
        .set_accessed(source.accessed()?)
        .set_modified(source.modified()?)
        .set_created(source.created()?);
    written.set_times(times)?;
    if source.permissions().readonly() {
        written.set_permissions(source.permissions())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_file_copy/tests/native.rs"]
mod tests;
