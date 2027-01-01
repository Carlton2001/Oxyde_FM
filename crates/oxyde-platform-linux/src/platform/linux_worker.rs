//! Self-workers for native decoders, as Nautilus runs its thumbnailers apart: a
//! hostile file only reaches a confined process, bounded in private memory and in time.
use super::linux_sandbox::{self, Launch, Profile, Source};
use super::linux_spawn::{Command, Started};
use rustix::process::{
    kill_process_group, waitid, waitpid, Pid, Signal, WaitId, WaitIdOptions, WaitIdStatus,
    WaitOptions,
};
use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout};
use std::time::{Duration, Instant};

/// The Windows parent sends it once the job is attached; the worker waits for it.
const START_GATE: u8 = 0xA7;
const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(50);

/// The program itself, which serves as its own worker.
pub(super) fn program() -> io::Result<PathBuf> {
    Ok(installed(std::env::current_exe()?))
}

/// A package update replaces the program of a running Oxyde, which the kernel then names
/// with " (deleted)" at the end: the new one is at the same place.
fn installed(running: PathBuf) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    if running.exists() {
        return running;
    }
    let replacement = running
        .as_os_str()
        .as_bytes()
        .strip_suffix(b" (deleted)")
        .map(|path| PathBuf::from(OsStr::from_bytes(path)));
    match replacement {
        Some(replacement) if replacement.is_file() => replacement,
        _ => running,
    }
}

pub(super) struct Worker {
    pid: Pid,
    input: ChildStdin,
    output: ChildStdout,
}

impl Worker {
    /// `memory_bytes` bounds private writable memory; mapped code does not count. The
    /// worker receives `path` already open, so it needs no access to the user's files.
    pub(super) fn start(
        executable: &Path,
        mode: &str,
        path: Option<&Path>,
        memory_bytes: u64,
    ) -> io::Result<Self> {
        let source = path.map(document).transpose()?;
        Self::start_on(executable, mode, source, memory_bytes)
    }

    /// As `start`, for a document already open, which may have no path.
    pub(super) fn start_on(
        executable: &Path,
        mode: &str,
        source: Option<Source>,
        memory_bytes: u64,
    ) -> io::Result<Self> {
        let profile = Profile::of(mode);
        if profile.reads_media() {
            refresh_media_registry(executable);
        }
        Self::launch_on(
            executable,
            profile,
            source,
            memory_bytes,
            |command, source| {
                command
                    .arg(oxyde_preview_protocol::modes::PREVIEW_FLAG)
                    .arg(mode);
                if let Some(source) = source {
                    command.arg(source);
                }
            },
        )
    }

    /// Any confined worker: `arguments` receive the document's path as it sees it.
    pub(super) fn launch(
        executable: &Path,
        profile: Profile,
        path: Option<&Path>,
        memory_bytes: u64,
        arguments: impl FnOnce(&mut Command, Option<&OsStr>),
    ) -> io::Result<Self> {
        let source = path.map(document).transpose()?;
        Self::launch_on(executable, profile, source, memory_bytes, arguments)
    }

    fn launch_on(
        executable: &Path,
        profile: Profile,
        source: Option<Source>,
        memory_bytes: u64,
        arguments: impl FnOnce(&mut Command, Option<&OsStr>),
    ) -> io::Result<Self> {
        // glibc reserves 64 MiB per thread arena, which decoders with many threads would
        // spend on reservations rather than pixels: the launch limits arenas to two.
        let launch = linux_sandbox::command(executable, profile, source)?;
        Self::begin(launch, memory_bytes, arguments)
    }

    /// Starts the worker of `launch`, which its `arguments` complete.
    pub(super) fn begin(
        mut launch: Launch,
        memory_bytes: u64,
        arguments: impl FnOnce(&mut Command, Option<&OsStr>),
    ) -> io::Result<Self> {
        arguments(&mut launch.command, launch.source.as_deref());
        let Started { pid, input, output } = launch.start(memory_bytes)?;
        let mut worker = Self { pid, input, output };
        worker.send(&[START_GATE])?;
        Ok(worker)
    }

    pub(super) fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.input.write_all(bytes)?;
        self.input.flush()
    }

    pub(super) fn read_exact(
        &mut self,
        mut buffer: &mut [u8],
        deadline: Instant,
    ) -> io::Result<()> {
        while !buffer.is_empty() {
            self.wait_readable(deadline)?;
            match self.output.read(buffer)? {
                0 => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Preview worker exited",
                    ))
                }
                read => buffer = &mut buffer[read..],
            }
        }
        Ok(())
    }

    /// The whole output of a one-request worker, refused beyond `limit` bytes.
    pub(super) fn read_to_end(&mut self, limit: usize, deadline: Instant) -> io::Result<Vec<u8>> {
        self.read_to_end_checked(limit, deadline, &|| Ok(()))
    }

    /// As `read_to_end`, and `checkpoint` can stop the wait for a cancelled request.
    pub(super) fn read_to_end_checked(
        &mut self,
        limit: usize,
        deadline: Instant,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut chunk = [0; 64 * 1024];
        loop {
            while !self.readable(CHECKPOINT_INTERVAL.min(remaining(deadline)?))? {
                checkpoint()?;
            }
            match self.output.read(&mut chunk)? {
                0 => return Ok(bytes),
                read if bytes.len() + read > limit => {
                    return Err(io::Error::new(
                        io::ErrorKind::FileTooLarge,
                        "Preview worker reply exceeds its limit",
                    ))
                }
                read => bytes.extend_from_slice(&chunk[..read]),
            }
        }
    }

    /// For a conversation in both directions, where writes must not block the parent.
    pub(super) fn prepare_duplex(&mut self, pipe_bytes: usize) -> io::Result<()> {
        use rustix::pipe::fcntl_setpipe_size;
        // Refused beyond the system's limit: only slower, then.
        let _ = fcntl_setpipe_size(&self.input, pipe_bytes);
        let _ = fcntl_setpipe_size(&self.output, pipe_bytes);
        rustix::fs::fcntl_setfl(&self.input, rustix::fs::OFlags::NONBLOCK)?;
        Ok(())
    }

    /// For large replies, fewer waits. Refused beyond the system's limit: only slower, then.
    pub(super) fn enlarge_output(&self, pipe_bytes: usize) {
        let _ = rustix::pipe::fcntl_setpipe_size(&self.output, pipe_bytes);
    }

    pub(super) fn read_available(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.output.read(buffer)
    }

    pub(super) fn write_available(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.input.write(bytes)
    }

    pub(super) fn writable(&self, timeout: Duration) -> io::Result<bool> {
        poll_one(&self.input, rustix::event::PollFlags::OUT, timeout)
    }

    /// The worker's exit status, once it has ended by itself. It is reaped on release only,
    /// so that its number, which is also its group's, stays its own until then.
    fn ended(&self) -> io::Result<Option<WaitIdStatus>> {
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        Ok(waitid(WaitId::Pid(self.pid), options)?)
    }

    /// Whether the worker succeeded, once it has ended by itself before `limit`.
    pub(super) fn wait_exit(&self, limit: Instant) -> io::Result<bool> {
        loop {
            if let Some(status) = self.ended()? {
                return Ok(status.exit_status() == Some(0));
            }
            if Instant::now() >= limit {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Worker did not exit",
                ));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Lets the worker end on its own after a close request, then reaps it.
    pub(super) fn finish(self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !matches!(self.ended(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_readable(&self, deadline: Instant) -> io::Result<()> {
        while !self.readable(remaining(deadline)?)? {}
        Ok(())
    }

    /// Output to read, or closed (the read tells which), within `timeout`.
    pub(super) fn readable(&self, timeout: Duration) -> io::Result<bool> {
        poll_one(&self.output, rustix::event::PollFlags::IN, timeout)
    }
}

fn poll_one(
    descriptor: &impl std::os::fd::AsFd,
    flags: rustix::event::PollFlags,
    timeout: Duration,
) -> io::Result<bool> {
    use rustix::event::{poll, PollFd, Timespec};
    let timeout = Timespec {
        tv_sec: timeout.as_secs() as i64,
        tv_nsec: timeout.subsec_nanos().into(),
    };
    let mut descriptors = [PollFd::new(descriptor, flags)];
    match poll(&mut descriptors, Some(&timeout)) {
        Ok(ready) => Ok(ready > 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Ends a worker not reaped yet with all it started, by the group the sandbox gives it.
/// Bubblewrap is several processes, and killing the first alone leaves the others.
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = kill_process_group(self.pid, Signal::KILL);
        while let Err(rustix::io::Errno::INTR) = waitpid(Some(self.pid), WaitOptions::empty()) {}
    }
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Preview worker exceeded its deadline",
        ));
    }
    Ok(remaining)
}

fn document(path: &Path) -> io::Result<Source<'_>> {
    Ok(Source {
        path: Some(path),
        file: open_document(path)?,
    })
}

/// The document as one descriptor. A named pipe would block its opening, and only
/// regular files are documents.
pub(super) fn open_document(path: &Path) -> io::Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Preview source is not a regular file",
        ));
    }
    Ok(file)
}

/// GStreamer scans every plugin when its registry is missing or outdated, which costs
/// seconds: a worker that opens no document brings Oxyde's registry up to date once per
/// session, before the first media worker. Other workers only read it.
fn refresh_media_registry(executable: &Path) {
    static REFRESHED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut refreshed = REFRESHED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if std::mem::replace(&mut *refreshed, true) {
        return;
    }
    forget_outdated_registry();
    let deadline = Instant::now() + Duration::from_secs(60);
    if let Err(error) = Worker::start(executable, "media-registry", None, 1024 * 1024 * 1024)
        .and_then(|mut worker| worker.read_to_end(0, deadline))
    {
        log::warn!("GStreamer registry not refreshed: {error}");
    }
}

/// GStreamer rescans a plugin only when its own file changes, not the libraries it
/// loads: once RPM Fusion's FFmpeg replaced Fedora's, the registry would still list
/// the old decoders. Installing a library rewrites the linker cache, so a cache of
/// another date starts the registry over.
fn forget_outdated_registry() {
    let Some(directory) = linux_sandbox::registry() else {
        return;
    };
    let stamp = directory.join("ld.so.cache.stamp");
    let Ok(modified) =
        std::fs::metadata("/etc/ld.so.cache").and_then(|metadata| metadata.modified())
    else {
        return;
    };
    let current = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string();
    if std::fs::read_to_string(&stamp).is_ok_and(|previous| previous == current) {
        return;
    }
    match std::fs::remove_file(directory.join("registry.bin")) {
        Ok(()) => log::info!("Linker cache changed: GStreamer registry rebuilt"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return log::warn!("Outdated GStreamer registry kept: {error}"),
    }
    if let Err(error) = std::fs::write(&stamp, current) {
        log::warn!("GStreamer registry stamp not written: {error}");
    }
}

#[cfg(test)]
#[path = "linux_worker/tests/program.rs"]
mod tests;
