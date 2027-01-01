//! Windowed write-back of a large copy: CopyFileEx would fill the cache at memory
//! speed, then wait for the device in its final flush, at 100 %. Each window of
//! the main stream is written to the device on a helper thread, without the
//! device's own cache flush, while the next one is copied; the copy waits for the
//! previous window before going on. Progress then follows the device, and the
//! output's verification, reading behind the copy, finishes with it.
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc;

/// Main streams below this size are flushed once, at their end.
pub(super) const WINDOWED_MIN: u64 = 64 << 20;
/// Written between two flushes: two windows at most are waiting for the device.
pub(super) const WINDOW: u64 = 32 << 20;

#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtFlushBuffersFileEx(
        handle: *mut std::ffi::c_void,
        flags: u32,
        parameters: *mut std::ffi::c_void,
        size: u32,
        status: *mut IoStatusBlock,
    ) -> i32;
    fn NtQueryVolumeInformationFile(
        handle: *mut std::ffi::c_void,
        status: *mut IoStatusBlock,
        information: *mut std::ffi::c_void,
        length: u32,
        class: u32,
    ) -> i32;
}

/// Asks the volume holding `file` for one of its information classes.
pub(super) fn volume_information<T>(file: &File, information: &mut T, class: u32) -> bool {
    let mut status = IoStatusBlock {
        status: 0,
        information: 0,
    };
    let result = unsafe {
        NtQueryVolumeInformationFile(
            file.as_raw_handle(),
            &mut status,
            (&raw mut *information).cast(),
            size_of::<T>() as u32,
            class,
        )
    };
    result == 0
}

/// Whether the volume is a device of this computer; None when it does not tell.
fn local(file: &File) -> Option<bool> {
    const FILE_REMOTE_DEVICE: u32 = 0x10;
    #[repr(C)]
    #[derive(Default)]
    struct Device {
        kind: u32,
        characteristics: u32,
    }
    let mut device = Device::default();
    // FileFsDeviceInformation.
    volume_information(file, &mut device, 4)
        .then_some(device.characteristics & FILE_REMOTE_DEVICE == 0)
}

pub(super) fn on_network(file: &File) -> bool {
    local(file) == Some(false)
}

/// Whether `file` is seen through the share of a WSL distribution, whose creation date is
/// the older of the access and write dates: it moves when the file is read.
pub(super) fn on_wsl(file: &File) -> bool {
    on_network(file) && file_system_is(file, &["9P"])
}

/// Whether files written to the device by `write_out` only miss the flush of its
/// cache, which one of them then asks for all: a local volume whose file system logs
/// its metadata. Others flush each file completely: a server answers for its own
/// device, and FAT and exFAT keep no log to replay after a power cut.
pub(super) fn shares_device_flush(file: &File) -> bool {
    local(file) == Some(true) && file_system_is(file, &["NTFS", "ReFS"])
}

/// Whether the volume of `file` may hold links, as far as it tells.
pub(super) fn holds_links(file: &File) -> bool {
    const FILE_SUPPORTS_REPARSE_POINTS: u32 = 0x80;
    file_system(file).is_none_or(|it| it.attributes & FILE_SUPPORTS_REPARSE_POINTS != 0)
}

/// Whether files of the volume may share their blocks, as on ReFS and Dev Drives.
pub(super) fn shares_blocks(file: &File) -> bool {
    const FILE_SUPPORTS_BLOCK_REFCOUNTING: u32 = 0x0800_0000;
    file_system(file).is_some_and(|it| it.attributes & FILE_SUPPORTS_BLOCK_REFCOUNTING != 0)
}

#[repr(C)]
#[derive(Default)]
struct FileSystem {
    attributes: u32,
    component_length: i32,
    name_bytes: u32,
    name: [u16; 32],
}

fn file_system(file: &File) -> Option<FileSystem> {
    let mut system = FileSystem::default();
    // FileFsAttributeInformation.
    volume_information(file, &mut system, 5).then_some(system)
}

fn file_system_is(file: &File, known: &[&str]) -> bool {
    let Some(system) = file_system(file) else {
        return false;
    };
    let name = system.name.get(..system.name_bytes as usize / 2);
    known
        .iter()
        .any(|known| name.is_some_and(|name| known.encode_utf16().eq(name.iter().copied())))
}

/// Makes the name `file` just took in the held `parent` durable. One that may not write it
/// flushes nothing: the folder is flushed instead, or nothing on a share, whose server
/// answered for the rename and flushed the content before it.
pub(super) fn sync_name(file: &File, parent: &File) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{
        FILE_ADD_FILE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    if super::windows_file_copy::writes(file) {
        return file.sync_all();
    }
    if on_network(file) {
        return Ok(());
    }
    super::windows_no_reparse::reopen(
        parent,
        FILE_ADD_FILE.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
    )?
    .sync_all()
}

/// Writes the file's data and metadata to the device, without waiting for the device's
/// own cache. False when the file system did not: the file then needs a complete flush.
pub(super) fn write_out(file: &File) -> bool {
    const FLUSH_FLAGS_NO_SYNC: u32 = 0x2;
    flush(file, FLUSH_FLAGS_NO_SYNC) == 0
}

/// Writes the file's data to the device, without its metadata nor waiting for
/// the device's cache: the final flush still does both.
pub(super) fn write_back(file: &File) -> io::Result<()> {
    const FLUSH_FLAGS_FILE_DATA_ONLY: u32 = 0x1;
    const FLUSH_FLAGS_NO_SYNC: u32 = 0x2;
    let result = flush(file, FLUSH_FLAGS_FILE_DATA_ONLY | FLUSH_FLAGS_NO_SYNC);
    if result < 0 {
        // A file system without this flush: a complete one.
        return unsafe {
            windows::Win32::Storage::FileSystem::FlushFileBuffers(
                windows::Win32::Foundation::HANDLE(file.as_raw_handle()),
            )
        }
        .map_err(|error| io::Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32));
    }
    Ok(())
}

/// The status of a flush: negative when refused, zero once done.
fn flush(file: &File, flags: u32) -> i32 {
    const STATUS_PENDING: i32 = 0x103;
    // The I/O manager completes a flush before returning, asynchronous handle or
    // not; kept alive anyway should it ever report one still pending.
    let mut status = Box::new(IoStatusBlock {
        status: 0,
        information: 0,
    });
    let result = unsafe {
        NtFlushBuffersFileEx(
            file.as_raw_handle(),
            flags,
            std::ptr::null_mut(),
            0,
            &mut *status,
        )
    };
    if result == STATUS_PENDING {
        std::mem::forget(status);
    }
    result
}

/// Flushes a duplicate of the output on its own thread, one window at a time.
pub(super) struct Flusher {
    requests: Option<mpsc::Sender<()>>,
    done: mpsc::Receiver<io::Result<()>>,
    pending: bool,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Flusher {
    pub fn new(output: File) -> io::Result<Self> {
        let (requests, received) = mpsc::channel::<()>();
        let (sender, done) = mpsc::channel();
        let priority = super::current_thread_priority();
        let thread = std::thread::Builder::new()
            .name("copy-flush".into())
            .spawn(move || {
                if let Some(priority) = priority {
                    super::apply_thread_priority(priority);
                }
                while received.recv().is_ok() {
                    if sender.send(write_back(&output)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests: Some(requests),
            done,
            pending: false,
            thread: Some(thread),
        })
    }

    /// Waits for the window being flushed, if any.
    pub fn wait(&mut self) -> io::Result<()> {
        if !std::mem::take(&mut self.pending) {
            return Ok(());
        }
        let _timer = crate::systems::copy_diagnostics::Timer::start(
            crate::systems::copy_diagnostics::Phase::Flush,
        );
        self.done
            .recv()
            .map_err(|_| io::Error::other("Copy flush thread ended"))?
    }

    /// Flushes what is written so far, once the previous window is on the device.
    pub fn flush(&mut self) -> io::Result<()> {
        self.wait()?;
        self.requests
            .as_ref()
            .and_then(|requests| requests.send(()).ok())
            .ok_or_else(|| io::Error::other("Copy flush thread ended"))?;
        self.pending = true;
        Ok(())
    }
}

impl Drop for Flusher {
    fn drop(&mut self) {
        // Ends the thread after the window it may be flushing.
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[path = "windows_copy_flush/tests/shared_flush.rs"]
mod tests;
