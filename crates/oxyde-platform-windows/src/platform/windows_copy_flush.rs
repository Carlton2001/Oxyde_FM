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
}

/// Writes the file's data to the device, without its metadata nor waiting for
/// the device's cache: the final flush still does both.
pub(super) fn write_back(file: &File) -> io::Result<()> {
    const FLUSH_FLAGS_FILE_DATA_ONLY: u32 = 0x1;
    const FLUSH_FLAGS_NO_SYNC: u32 = 0x2;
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
            FLUSH_FLAGS_FILE_DATA_ONLY | FLUSH_FLAGS_NO_SYNC,
            std::ptr::null_mut(),
            0,
            &mut *status,
        )
    };
    if result == STATUS_PENDING {
        std::mem::forget(status);
        return Ok(());
    }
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
