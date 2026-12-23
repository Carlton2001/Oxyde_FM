//! Measured high-water admission/stop policy. These are not hard process limits.
use oxyde_platform_api::systems::kept_handles;
use std::{
    io,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows::Win32::System::{
    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    Threading::{GetCurrentProcess, GetProcessHandleCount},
};

const PARENT_COMMIT: u64 = 2 * 1024 * 1024 * 1024;
const PARENT_HANDLES: u32 = 8192;
const WORKER_HANDLES: u32 = 4096;
const MIN_AVAILABLE: u64 = 512 * 1024 * 1024;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug)]
struct Sample {
    parent_commit: u64,
    parent_handles: u32,
    /// Those archive operations keep for their files, which have a ceiling of their own.
    kept_handles: usize,
    available_physical: u64,
    total_physical: u64,
    available_commit: u64,
}
impl Sample {
    fn read() -> io::Result<Self> {
        let process = unsafe { GetCurrentProcess() };
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        counters.cb = std::mem::size_of_val(&counters) as u32;
        let mut handles = 0;
        let kept;
        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        unsafe {
            // Before the count of all: one more kept in between adds to the others.
            kept = kept_handles::open();
            GetProcessMemoryInfo(
                process,
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                counters.cb,
            )?;
            GetProcessHandleCount(process, &mut handles)?;
            GlobalMemoryStatusEx(&mut memory)?;
        }
        Ok(Self {
            parent_commit: counters.PrivateUsage as u64,
            parent_handles: handles,
            kept_handles: kept,
            available_physical: memory.ullAvailPhys,
            total_physical: memory.ullTotalPhys,
            available_commit: memory.ullAvailPageFile,
        })
    }
    /// 512 MiB on a roomy machine, less on a small one: a fixed floor would refuse
    /// every preview of a 4 GB machine with a browser open.
    fn minimum_physical(&self) -> u64 {
        (self.total_physical / 16).clamp(128 * 1024 * 1024, MIN_AVAILABLE)
    }
    /// What a leak would grow: every handle the archive operations do not account for.
    fn other_handles(&self) -> usize {
        (self.parent_handles as usize).saturating_sub(self.kept_handles)
    }
    fn admitted(self) -> bool {
        self.parent_commit < PARENT_COMMIT
            && self.other_handles() < PARENT_HANDLES as usize
            && self.available_physical >= self.minimum_physical()
            && self.available_commit >= MIN_AVAILABLE
    }
}
pub(super) struct Memory {
    pub total_physical: u64,
    /// Physical or commit, whichever is shorter.
    pub available: u64,
}
pub(super) fn memory() -> io::Result<Memory> {
    let sample = Sample::read()?;
    Ok(Memory {
        total_physical: sample.total_physical,
        available: sample.available_physical.min(sample.available_commit),
    })
}
pub(super) fn check() -> io::Result<()> {
    type Cached = Option<(Instant, Result<Sample, String>)>;
    static SAMPLE: OnceLock<Mutex<Cached>> = OnceLock::new();
    let mut cached = SAMPLE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| io::Error::other("Resource pressure monitor unavailable"))?;
    if cached
        .as_ref()
        .is_none_or(|(time, _)| time.elapsed() >= SAMPLE_INTERVAL)
    {
        let sample = Sample::read().map_err(|error| error.to_string());
        if sample.as_ref().is_ok_and(|sample| !sample.admitted()) {
            log::warn!("Resource pressure suspends parser admission: {sample:?}");
        }
        *cached = Some((Instant::now(), sample));
    }
    match &cached.as_ref().expect("sample initialized").1 {
        Ok(sample) if sample.admitted() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "System resource pressure stopped parser work",
        )),
        Err(error) => Err(io::Error::other(format!(
            "Resource pressure measurement failed: {error}"
        ))),
    }
}

pub(super) fn check_worker(process: windows::Win32::Foundation::HANDLE) -> io::Result<()> {
    use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    let mut handles = 0;
    if let Err(error) = unsafe { GetProcessHandleCount(process, &mut handles) } {
        // Exit can race the counter query; a confirmed exit owns no live budget.
        if unsafe { WaitForSingleObject(process, 0) } == WAIT_OBJECT_0 {
            return Ok(());
        }
        return Err(io::Error::other(format!(
            "Worker handle measurement failed: {error}"
        )));
    }
    if handles >= WORKER_HANDLES {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Worker handle pressure stopped parser work",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_resource_pressure/tests/policy.rs"]
mod tests;
