//! Files a phone takes and gives in one piece, as Nautilus does: through GVfs's folder they go
//! by parts, a third more slowly, and an interrupted one stays on the phone. A transfer in
//! one piece is not cancelled: a Pixel 7 no longer answers after some cancelled ones, until
//! it is plugged in again. Hence the largest size, two seconds of USB 2.
use super::library::{gio, GError, Gio};
use super::{ask_size, failure, file_at, on_gvfs, on_phone, place, Owned};
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const LARGEST: u64 = 64 << 20;
/// How many times a file just sent is asked for, and how long between two: GVfs may not know
/// it at once.
const ASKED: usize = 5;
const ASKED_AGAIN: Duration = Duration::from_millis(200);

/// Sends `source`, `size` bytes of this computer opened as `input`, to a new file of a phone.
/// None where it goes by parts: elsewhere, for a larger file, or when GVfs could not. With
/// `no_parts`, the device takes none: any size goes, and `progress` failing cancels it.
pub(in super::super) fn send(
    source: &Path,
    input: &File,
    destination: &Path,
    size: u64,
    no_parts: bool,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<Option<File>> {
    // GVfs would ask itself for a file it serves. A size may read as zero before a content.
    if (size > LARGEST && !no_parts)
        || !on_phone(destination)
        || on_gvfs(input)
        || (size == 0 && input.read_at(&mut [0], 0)? > 0)
    {
        return Ok(None);
    }
    if let Err(message) = transfer(source, destination, no_parts, progress) {
        log::debug!("{} not sent whole: {message}", destination.display());
        return Ok(None);
    }
    sent(destination, &mut || {
        let output = File::open(destination)?;
        ask_size(&output)?;
        Ok(output)
    })
    .map(Some)
}

/// The file sent whole to `destination`. One that cannot be opened stays there: nothing proves
/// then that it is the one sent, and the error names it.
fn sent(destination: &Path, open: &mut dyn FnMut() -> io::Result<File>) -> io::Result<File> {
    for _ in 1..ASKED {
        match open() {
            Ok(output) => return Ok(output),
            Err(error) => log::debug!("{} not opened yet: {error}", destination.display()),
        }
        std::thread::sleep(ASKED_AGAIN);
    }
    open().map_err(|error| {
        let detail = format!(
            "{} was sent and left there, but cannot be opened: {error}",
            destination.display()
        );
        io::Error::new(error.kind(), detail)
    })
}

/// Sends an empty file to a folder of a phone, for a device that lets nobody create one.
pub(in super::super) fn send_empty(folder: &File, name: &Path) -> Option<File> {
    let destination = place(folder)?.join(name);
    let source = Path::new("/dev/null");
    if !on_phone(&destination) {
        return None;
    }
    match transfer(source, &destination, false, &mut |_| Ok(())) {
        Ok(()) => File::open(destination).ok(),
        Err(message) => {
            log::debug!("{} not sent: {message}", destination.display());
            None
        }
    }
}

/// The content of `file` brought from a phone, in a file of this computer that goes once
/// closed. None where it is read by parts.
pub(in super::super) fn bring(file: &File) -> Option<File> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let source = place(file)?;
    if !on_phone(&source) {
        return None;
    }
    let size = file.metadata().ok()?.len();
    // In memory, and in a folder no other user enters.
    let folder = dirs::runtime_dir()?;
    if !(1..=LARGEST).contains(&size) || room(&folder)? < 2 * size {
        return None;
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let target = folder.join(format!("oxyde-{}-{number}", std::process::id()));
    let brought = transfer(&source, &target, false, &mut |_| Ok(()))
        .and_then(|()| File::open(&target).map_err(|error| error.to_string()));
    let _ = std::fs::remove_file(&target);
    match brought {
        // A phone may convert a video it gives whole.
        Ok(brought) if brought.metadata().is_ok_and(|given| given.len() == size) => Some(brought),
        Ok(_) => None,
        Err(message) => {
            log::debug!("{} not read whole: {message}", source.display());
            None
        }
    }
}

fn room(folder: &Path) -> Option<u64> {
    let status = rustix::fs::statvfs(folder).ok()?;
    Some(status.f_bavail.saturating_mul(status.f_frsize))
}

/// What GIO reports to during a copy.
struct Report<'a> {
    gio: &'static Gio,
    progress: &'a mut dyn FnMut(u64) -> io::Result<()>,
    /// Cancelled when `progress` fails.
    cancellable: Option<Owned>,
}

/// GIO's own copy: GVfs hands the whole file over when one side is a phone.
fn transfer(
    source: &Path,
    target: &Path,
    stoppable: bool,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> Result<(), String> {
    let gio = gio().ok_or("GIO unavailable")?;
    let sides = [source, target].map(|path| file_at(gio, path));
    let [Some((source, from_phone)), Some((target, to_phone))] = sides else {
        return Err("Invalid path".into());
    };
    // Without GVfs's module, GIO would copy by parts through the folder.
    if !from_phone && !to_phone {
        return Err("GVfs unavailable".into());
    }
    // SAFETY: a new object, released with the report.
    let new_cancellable = || Owned::new(gio, unsafe { (gio.g_cancellable_new)() });
    let mut report = Report {
        gio,
        progress,
        cancellable: stoppable.then(new_cancellable).flatten(),
    };
    let cancellable = report
        .cancellable
        .as_ref()
        .map_or(std::ptr::null_mut(), |cancellable| cancellable.1);
    let mut error: *mut GError = std::ptr::null_mut();
    // SAFETY: live objects; the callback only runs during this call, on this thread, with the
    // report it is given.
    let copied = unsafe {
        (gio.g_file_copy)(
            source.1,
            target.1,
            0,
            cancellable,
            Some(advanced),
            (&raw mut report).cast(),
            &mut error,
        )
    };
    if copied != 0 {
        return Ok(());
    }
    if error.is_null() {
        return Err("Unknown failure".into());
    }
    // SAFETY: GIO filled the error.
    Err(unsafe { failure(gio, error) }.message)
}

unsafe extern "C" fn advanced(current: i64, _total: i64, data: *mut c_void) {
    // SAFETY: `transfer` passes its report, borrowed by nothing else during the copy.
    let report = unsafe { &mut *data.cast::<Report<'_>>() };
    let going_on = (report.progress)(u64::try_from(current).unwrap_or(0)).is_ok();
    if let (false, Some(cancellable)) = (going_on, &report.cancellable) {
        // SAFETY: a live cancellable.
        unsafe { (report.gio.g_cancellable_cancel)(cancellable.1) };
    }
}

#[cfg(test)]
#[path = "whole_files/tests/phone.rs"]
mod tests;
