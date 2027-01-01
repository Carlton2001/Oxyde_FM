//! Common admission for all Oxyde parser workers, including runtime preparation.
//! Reservations are logical committed-memory envelopes, not measurements of RSS.
use crate::utils::archive_io_protocol::{MAX_ENCODE_MEMORY, MIN_ENCODE_MEMORY};
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;

const MEMORY_BYTES: usize = 5 * 512 * 1024 * 1024;
const INTERACTIVE_RESERVE: usize = 512 * 1024 * 1024;
/// Six persistent sessions (image, PDF, audio, archive, icon, batch rename fields) each
/// hold one: one more must stay free for a one-shot Office preview, a listing or a video.
const MAX_WORKERS: usize = 7;
const ADMISSION_TIME: Duration = Duration::from_secs(30);
const GIB: u64 = 1024 * 1024 * 1024;

/// The aggregate a worker counts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pool {
    /// Every worker that parses a file: previews, listings, archive decoding. Its total
    /// does not depend on the computer.
    Common,
    /// An archive encoder, on a computer with memory to spare. It parses nothing, only
    /// compresses bytes its parent reads, and takes nothing from the others' total.
    Encoder,
    /// A session beyond the first for a folder's thumbnails or icons. It has a total of
    /// its own on a computer with memory to spare; elsewhere it borrows from the common
    /// one, and only what leaves room for everything else.
    Grid,
}

/// The most sessions decoding thumbnails at once.
pub(super) const MAX_THUMBNAIL_SESSIONS: usize = 4;
pub(super) const THUMBNAIL_SESSION_BYTES: usize = 512 * 1024 * 1024;
/// Shell icon sessions, one of which counts in the common total.
pub(super) const ICON_SESSIONS: usize = 3;
pub(super) const ICON_SESSION_BYTES: usize = 256 * 1024 * 1024;
/// Video thumbnail sessions, where the grid has memory of its own.
pub(super) const MAX_VIDEO_SESSIONS: usize = 2;
pub(super) const VIDEO_SESSION_BYTES: usize = 512 * 1024 * 1024;
/// PDF sessions, the second one only where the grid has memory of its own.
pub(super) const PDF_SESSIONS: usize = 2;
pub(super) const PDF_SESSION_BYTES: usize = 512 * 1024 * 1024;
/// What a borrowed session leaves free: a document, a video or an archive starts at once.
const SPARE_BYTES: usize = 1024 * 1024 * 1024;
const SPARE_WORKERS: usize = 2;

/// Below, as on a computer sold with 4 GiB, sessions beyond the first would push the
/// others into the page file.
const SMALL_GIB: u64 = 7;

fn thumbnail_sessions_for(total_physical: u64, processors: usize) -> usize {
    // A computer sold with 16 or 32 GiB reports a little less.
    match (total_physical / GIB, processors) {
        (30.., 12..) => MAX_THUMBNAIL_SESSIONS,
        (15.., 8..) => 3,
        (SMALL_GIB.., 4..) => 2,
        _ => 1,
    }
}
pub(super) fn thumbnail_sessions() -> usize {
    static SESSIONS: OnceLock<usize> = OnceLock::new();
    *SESSIONS.get_or_init(|| {
        let processors = std::thread::available_parallelism().map_or(1, |count| count.get());
        super::windows_resource_pressure::memory().map_or(1, |memory| {
            thumbnail_sessions_for(memory.total_physical, processors)
        })
    })
}
fn video_sessions_for(thumbnail_sessions: usize) -> usize {
    (thumbnail_sessions / 2).clamp(1, MAX_VIDEO_SESSIONS)
}
pub(super) fn video_sessions() -> usize {
    video_sessions_for(thumbnail_sessions())
}
fn grid_ceiling(total_physical: u64, thumbnail_sessions: usize) -> usize {
    if total_physical < 15 * GIB {
        0
    } else {
        thumbnail_sessions * THUMBNAIL_SESSION_BYTES
            + (ICON_SESSIONS - 1) * ICON_SESSION_BYTES
            + (PDF_SESSIONS - 1) * PDF_SESSION_BYTES
            + video_sessions_for(thumbnail_sessions) * VIDEO_SESSION_BYTES
    }
}
fn installed_grid_ceiling() -> usize {
    static CEILING: OnceLock<usize> = OnceLock::new();
    *CEILING.get_or_init(|| {
        super::windows_resource_pressure::memory().map_or(0, |memory| {
            grid_ceiling(memory.total_physical, thumbnail_sessions())
        })
    })
}
/// Whether the grid's sessions have their own total, apart from the common one.
pub(super) fn grid_has_own_memory() -> bool {
    installed_grid_ceiling() != 0
}
const GRID_WORKERS: usize =
    MAX_THUMBNAIL_SESSIONS + ICON_SESSIONS - 1 + MAX_VIDEO_SESSIONS + PDF_SESSIONS - 1;

/// The most the encoder pool may hold, or 0 where encoders share the common pool.
fn encoder_ceiling(total_physical: u64) -> u64 {
    // A computer sold with 16 GiB reports a little less.
    if total_physical < 15 * GIB {
        0
    } else {
        (total_physical / 8).clamp(2 * GIB, MAX_ENCODE_MEMORY)
    }
}
fn encoder_grant(ordinary: u64, ceiling: u64, total_physical: u64, available: u64) -> u64 {
    if total_physical < 5 * GIB {
        // Several LZMA2 threads would push a 4 GiB computer into its page file.
        return ordinary.min(MIN_ENCODE_MEMORY);
    }
    // Half of what is free now: the pressure monitor stops a worker that takes the rest.
    ordinary.max(ceiling.min(available / 2))
}
/// Hard limit for an encoder started now, from the `ordinary` one of its format.
pub(super) fn encoder_memory(ordinary: u64) -> u64 {
    match super::windows_resource_pressure::memory() {
        Ok(memory) => encoder_grant(
            ordinary,
            installed_encoder_ceiling() as u64,
            memory.total_physical,
            memory.available,
        ),
        Err(error) => {
            log::warn!("Cannot size the archive encoder: {error}");
            ordinary
        }
    }
}
fn installed_encoder_ceiling() -> usize {
    static CEILING: OnceLock<usize> = OnceLock::new();
    *CEILING.get_or_init(|| {
        super::windows_resource_pressure::memory()
            .map_or(0, |memory| encoder_ceiling(memory.total_physical) as usize)
    })
}
pub(super) fn encoder_pool() -> Pool {
    if installed_encoder_ceiling() == 0 {
        Pool::Common
    } else {
        Pool::Encoder
    }
}

#[derive(Default)]
struct Usage {
    bytes: usize,
    encoder_bytes: usize,
    workers: usize,
    large_bytes: usize,
    large_workers: usize,
}
struct Budget {
    /// Workers waiting for room: a borrowed or rested session gives its own back to them.
    waiting: AtomicUsize,
    usage: Mutex<Usage>,
    changed: Condvar,
    bytes: usize,
    workers: usize,
    reserve: usize,
    encoder_bytes: usize,
}
impl Budget {
    #[cfg(test)]
    fn new(bytes: usize, workers: usize) -> Arc<Self> {
        Self::with_reserve(bytes, workers, 0, 0)
    }
    fn with_reserve(
        bytes: usize,
        workers: usize,
        reserve: usize,
        encoder_bytes: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            waiting: AtomicUsize::new(0),
            usage: Mutex::new(Usage::default()),
            changed: Condvar::new(),
            bytes,
            workers,
            reserve,
            encoder_bytes,
        })
    }
    #[cfg(test)]
    fn acquire(
        self: &Arc<Self>,
        bytes: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
        timeout: Duration,
    ) -> io::Result<Permit> {
        self.acquire_in(Pool::Common, bytes, checkpoint, timeout)
    }
    fn acquire_in(
        self: &Arc<Self>,
        pool: Pool,
        bytes: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
        timeout: Duration,
    ) -> io::Result<Permit> {
        let encoder = pool == Pool::Encoder;
        let total = if encoder {
            self.encoder_bytes
        } else {
            self.bytes
        };
        if bytes == 0 || bytes > total {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid worker reservation",
            ));
        }
        let started = Instant::now();
        let large = encoder || (self.reserve != 0 && bytes > self.reserve);
        let mut waiting = None;
        loop {
            // Never call arbitrary caller code under the accounting lock.
            checkpoint()?;
            let mut usage = self
                .usage
                .lock()
                .map_err(|_| io::Error::other("Worker budget poisoned"))?;
            let leaves_process = !large || usage.large_workers < self.workers - 1;
            let fits = if encoder {
                bytes <= self.encoder_bytes - usage.encoder_bytes
            } else {
                bytes <= self.bytes - usage.bytes
                    && (!large
                        || bytes <= (self.bytes - self.reserve).saturating_sub(usage.large_bytes))
            };
            if usage.workers < self.workers && leaves_process && fits {
                usage.workers += 1;
                if large {
                    usage.large_workers += 1;
                }
                if encoder {
                    usage.encoder_bytes += bytes;
                } else {
                    usage.bytes += bytes;
                    if large {
                        usage.large_bytes += bytes;
                    }
                }
                return Ok(Permit {
                    budget: self.clone(),
                    pool,
                    bytes,
                    large,
                });
            }
            if started.elapsed() >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Global worker budget is busy",
                ));
            }
            waiting.get_or_insert_with(|| Waiting::new(self));
            let _ = self
                .changed
                .wait_timeout(usage, Duration::from_millis(10))
                .map_err(|_| io::Error::other("Worker budget poisoned"))?;
        }
    }
}
impl Budget {
    fn rested_must_yield(&self, rest: Duration) -> bool {
        rest >= RESTED && self.waiting.load(Ordering::Acquire) > 0
    }
    /// Takes `bytes` only when much more stays free, without waiting.
    fn borrow(self: &Arc<Self>, bytes: usize) -> io::Result<Permit> {
        let mut usage = self
            .usage
            .lock()
            .map_err(|_| io::Error::other("Worker budget poisoned"))?;
        if self.waiting.load(Ordering::Acquire) > 0
            || usage.workers + 1 + SPARE_WORKERS > self.workers
            || usage.bytes + bytes + SPARE_BYTES > self.bytes
        {
            return Err(no_room());
        }
        usage.workers += 1;
        usage.bytes += bytes;
        Ok(Permit {
            budget: self.clone(),
            pool: Pool::Common,
            bytes,
            large: false,
        })
    }
}
fn no_room() -> io::Error {
    io::Error::new(
        io::ErrorKind::ResourceBusy,
        "No memory to spare for another session",
    )
}
fn may_borrow() -> bool {
    static ENOUGH: OnceLock<bool> = OnceLock::new();
    *ENOUGH.get_or_init(|| {
        super::windows_resource_pressure::memory()
            .is_ok_and(|memory| memory.total_physical >= SMALL_GIB * GIB)
    })
}

struct Waiting<'a>(&'a Budget);
impl<'a> Waiting<'a> {
    fn new(budget: &'a Budget) -> Self {
        budget.waiting.fetch_add(1, Ordering::AcqRel);
        Self(budget)
    }
}
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.waiting.fetch_sub(1, Ordering::AcqRel);
    }
}
pub(super) struct Permit {
    budget: Arc<Budget>,
    pool: Pool,
    bytes: usize,
    large: bool,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut usage = self.budget.usage.lock().unwrap_or_else(|p| p.into_inner());
        usage.workers -= 1;
        if self.large {
            usage.large_workers -= 1;
        }
        if self.pool == Pool::Encoder {
            usage.encoder_bytes -= self.bytes;
        } else {
            usage.bytes -= self.bytes;
            if self.large {
                usage.large_bytes -= self.bytes;
            }
        }
        self.budget.changed.notify_all();
    }
}

static BUDGET: OnceLock<Arc<Budget>> = OnceLock::new();

/// Whether a session of `pool` must end now: it borrowed room another worker waits for.
pub(super) fn must_yield(pool: Pool) -> bool {
    pool == Pool::Grid
        && !grid_has_own_memory()
        && BUDGET
            .get()
            .is_some_and(|budget| budget.waiting.load(Ordering::Acquire) > 0)
}

/// Rest after which a session gives its room back to a worker that waits for some. Sooner,
/// a session in use would start again at each request.
const RESTED: Duration = Duration::from_secs(1);

/// Whether a session of `pool`, unused for `rest`, must end now for another worker.
pub(super) fn rested_must_yield(pool: Pool, rest: Duration) -> bool {
    pool == Pool::Common
        && BUDGET
            .get()
            .is_some_and(|budget| budget.rested_must_yield(rest))
}

pub(super) fn acquire(
    pool: Pool,
    bytes: usize,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Permit> {
    static GRID: OnceLock<Arc<Budget>> = OnceLock::new();
    let checkpoint = || {
        checkpoint()?;
        super::windows_resource_pressure::check()
    };
    if pool == Pool::Grid && grid_has_own_memory() {
        return GRID
            .get_or_init(|| Budget::with_reserve(installed_grid_ceiling(), GRID_WORKERS, 0, 0))
            .acquire_in(Pool::Common, bytes, &checkpoint, ADMISSION_TIME);
    }
    let budget = BUDGET.get_or_init(|| {
        Budget::with_reserve(
            MEMORY_BYTES,
            MAX_WORKERS,
            INTERACTIVE_RESERVE,
            installed_encoder_ceiling(),
        )
    });
    if pool == Pool::Grid {
        checkpoint()?;
        if !may_borrow() {
            return Err(no_room());
        }
        return budget.borrow(bytes);
    }
    budget.acquire_in(pool, bytes, &checkpoint, ADMISSION_TIME)
}

/// Every worker is in `root`; all but an encoder with its own pool are also in `common`
/// or `grid`, nested in it, so that memory an encoder may use is never open to a parser.
struct Jobs {
    root: OwnedHandle,
    common: OwnedHandle,
    /// Absent where the grid's sessions borrow from the common total.
    grid: Option<OwnedHandle>,
}
fn create_jobs(encoder_bytes: usize, grid_bytes: usize) -> io::Result<Jobs> {
    let grid_workers = if grid_bytes == 0 { 0 } else { GRID_WORKERS };
    let root = create_job_with_limits(
        MEMORY_BYTES + encoder_bytes + grid_bytes,
        MAX_WORKERS + grid_workers,
    )?;
    limit_processor(&root)?;
    Ok(Jobs {
        root,
        common: create_job_with_limits(MEMORY_BYTES, MAX_WORKERS)?,
        grid: (grid_bytes != 0)
            .then(|| create_job_with_limits(grid_bytes, GRID_WORKERS))
            .transpose()?,
    })
}
impl Jobs {
    fn attach(&self, pool: Pool, process: HANDLE) -> io::Result<()> {
        let assign = |job: &OwnedHandle| {
            unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), process) }
                .map_err(native)
        };
        assign(&self.root)?;
        match pool {
            Pool::Common => assign(&self.common),
            Pool::Grid => assign(self.grid.as_ref().unwrap_or(&self.common)),
            Pool::Encoder => Ok(()),
        }
    }
}
fn create_job_with_limits(bytes: usize, workers: usize) -> io::Result<OwnedHandle> {
    let raw = unsafe { CreateJobObjectW(None, None) }.map_err(native)?;
    let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_JOB_MEMORY
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    info.BasicLimitInformation.ActiveProcessLimit = workers as u32;
    info.JobMemoryLimit = bytes;
    unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    }
    .map_err(native)?;
    Ok(job)
}
fn limit_processor(job: &OwnedHandle) -> io::Result<()> {
    let cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
        ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 { CpuRate: 7000 },
    };
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectCpuRateControlInformation,
            (&cpu as *const JOBOBJECT_CPU_RATE_CONTROL_INFORMATION).cast(),
            std::mem::size_of_val(&cpu) as u32,
        )
    }
    .map_err(native)
}
fn native(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

/// Attach the shared jobs FIRST, then the per-worker job. Failure is terminal.
/// The caller must still hold its start gate (or suspended initial thread).
pub(super) fn attach(pool: Pool, process: HANDLE) -> io::Result<()> {
    static JOBS: OnceLock<Result<Jobs, String>> = OnceLock::new();
    JOBS.get_or_init(|| {
        create_jobs(installed_encoder_ceiling(), installed_grid_ceiling())
            .map_err(|error| error.to_string())
    })
    .as_ref()
    .map_err(|error| io::Error::other(error.clone()))?
    .attach(pool, process)
}

/// At most one reaper per worker can exist: each retains its admission slot until
/// Windows confirms exit. Failure to start a reaper conserves the reservation.
pub(super) fn retain_until_exit(
    process: HANDLE,
    permit: Permit,
    cleanup: impl FnOnce() + Send + 'static,
) {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::WaitForSingleObject;
    let handle = unsafe { BorrowedHandle::borrow_raw(process.0) }.try_clone_to_owned();
    let Ok(handle) = handle else {
        log::warn!("Cannot retain delayed worker handle; its budget remains reserved");
        std::mem::forget(permit);
        std::mem::forget(cleanup);
        return;
    };
    let pending = Arc::new(Mutex::new(Some((handle, permit, cleanup))));
    let retained = pending.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("worker-budget-reaper".into())
        .spawn(move || {
            let (handle, _permit, cleanup) = retained
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .unwrap();
            loop {
                if unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), 1000) }
                    == WAIT_OBJECT_0
                {
                    break;
                }
            }
            cleanup();
        })
    {
        log::warn!("Cannot supervise delayed worker: {error}; its budget remains reserved");
        std::mem::forget(pending);
    }
}

#[cfg(test)]
#[path = "windows_worker_budget/tests/admission.rs"]
mod tests;
