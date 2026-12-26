//! Names given to the items of a phone, and items removed, by GVfs's own requests. Before 1.58
//! (Ubuntu 24.04, Linux Mint 22, Debian 13), its folder only moves them: a new name fails in the
//! same folder, and is forgotten in another one. A file still open is not removed either, as
//! FUSE first renames it.
use super::library::{gio, GError, Gio};
use super::{failure, file_at, Owned};
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Names the item at `path`, on a phone, `name`. A name already taken is for the caller to
/// check: a phone may accept it twice.
pub(in super::super) fn give(path: &Path, name: &OsStr) -> Result<(), String> {
    let gio = gio().ok_or("GIO unavailable")?;
    let name = CString::new(name.as_bytes()).map_err(|error| error.to_string())?;
    let Some((file, true)) = file_at(gio, path) else {
        return Err("GVfs unavailable".into());
    };
    let mut error: *mut GError = std::ptr::null_mut();
    // SAFETY: a live file and a NUL-terminated name; the file returned is released here.
    let named = Owned::new(gio, unsafe {
        (gio.g_file_set_display_name)(file.1, name.as_ptr(), std::ptr::null_mut(), &mut error)
    });
    answer(gio, named.is_some(), error)
}

/// Whether the phone has an item at `path`, whatever its FUSE folder believes: that one goes on
/// describing a file still open by the name it was to take.
pub(in super::super) fn exists(path: &Path) -> bool {
    gio()
        .and_then(|gio| file_at(gio, path))
        // SAFETY: a live file.
        .is_some_and(|(file, _)| unsafe {
            (file.0.g_file_query_exists)(file.1, std::ptr::null_mut()) != 0
        })
}

/// Removes the file or the empty folder at `path`, on a phone. GVfs refuses another folder.
pub(in super::super) fn remove(path: &Path) -> Result<(), String> {
    let gio = gio().ok_or("GIO unavailable")?;
    let Some((file, true)) = file_at(gio, path) else {
        return Err("GVfs unavailable".into());
    };
    let mut error: *mut GError = std::ptr::null_mut();
    // SAFETY: a live file.
    let removed = unsafe { (gio.g_file_delete)(file.1, std::ptr::null_mut(), &mut error) };
    answer(gio, removed != 0, error)
}

fn answer(gio: &Gio, done: bool, error: *mut GError) -> Result<(), String> {
    if done {
        return Ok(());
    }
    if error.is_null() {
        return Err("Unknown failure".into());
    }
    // SAFETY: GIO filled the error.
    Err(unsafe { failure(gio, error) }.message)
}
