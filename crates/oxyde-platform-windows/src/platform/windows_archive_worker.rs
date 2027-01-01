//! Independent navigation/search admissions, bounded before archive parsing.
use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind, ArchiveListingFailure};
use crate::models::{CommandError, FileEntry};
use crate::utils::archive_listing_protocol::{self, Listed};
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

static SLOT: Mutex<()> = Mutex::new(());
static SEARCH_SLOT: Mutex<()> = Mutex::new(());
const MEMORY_BYTES: usize = 512 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(120);
fn failed() -> CommandError {
    CommandError::ArchiveError(ArchiveListingFailure::WorkerFailed.to_string())
}

/// Has the worker's executable copied and scanned by the antivirus before the first archive,
/// which waited about half a second for it. Gives up rather than take memory in use.
pub(super) fn warm() {
    let started = std::thread::Builder::new()
        .name("archive-listing-warm-up".into())
        .spawn(|| {
            let warmed = executable()
                .map_err(std::io::Error::other)
                .and_then(|path| warm_in(&path, &super::windows_preview_worker::checkpoint));
            if let Err(error) = warmed {
                log::debug!("Archive listing worker not prepared: {error}");
            }
        });
    if let Err(error) = started {
        log::debug!("Archive listing worker not prepared: {error}");
    }
}
fn warm_in(executable: &Path, checkpoint: &dyn Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut command = Command::new(executable);
    command.arg(archive_listing_protocol::HANDLE_FLAG);
    // The grid's pool: in the common one, waiting for room would end sessions at rest.
    let pool = super::windows_worker_budget::Pool::Grid;
    super::windows_worker_sandbox::Worker::start_duplex_in(command, pool, MEMORY_BYTES, checkpoint)
        .map(drop)
}

/// Navigation stops waiting, and stops its worker, when `checkpoint` refuses:
/// a listing the user left no longer holds the slot for the next one.
pub(super) fn run(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    internal: &str,
    with_index: bool,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Listed, CommandError> {
    let _slot = admission(&SLOT, None, checkpoint)?;
    let executable = executable()?;
    if !with_index {
        return run_in(&executable, path, secret, internal, DEADLINE, checkpoint).map(|entries| {
            Listed {
                entries,
                index: None,
            }
        });
    }
    let mut command = Command::new(executable);
    command
        .arg(archive_listing_protocol::HANDLE_FLAG)
        .arg(archive_listing_protocol::LISTED_MODE)
        .arg(path)
        .arg(internal);
    let bytes = confined(command, path, secret, DEADLINE, checkpoint)?;
    archive_listing_protocol::decode_listed(bytes, path, internal)
}
pub(super) fn run_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    internal: &str,
    deadline: Duration,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let mut command = Command::new(executable);
    command
        .arg(crate::utils::archive_listing_protocol::HANDLE_FLAG)
        .arg(archive_listing_protocol::DIRECTORY_MODE)
        .arg(path)
        .arg(internal);
    let bytes = confined(command, path, secret, deadline, checkpoint)?;
    archive_listing_protocol::decode(&bytes, path, internal)
}
#[cfg(feature = "test-support")]
pub(super) fn supervise(
    command: Command,
    path: &Path,
    internal: &str,
    deadline: Duration,
) -> Result<Vec<FileEntry>, CommandError> {
    let bytes = super::windows_preview_worker::supervise_bounded(
        command,
        deadline,
        MEMORY_BYTES,
        archive_listing_protocol::MAX_REPLY,
        "Archive listing timed out",
    )
    .map_err(|error| {
        log::warn!("Archive listing worker failed: {error}");
        match error.kind() {
            std::io::ErrorKind::TimedOut => CommandError::ArchiveError(
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::Seconds,
                    limit: deadline.as_secs(),
                }
                .to_string(),
            ),
            std::io::ErrorKind::FileTooLarge => {
                CommandError::ArchiveError(ArchiveListingFailure::MetadataLimit.to_string())
            }
            _ => failed(),
        }
    })?;
    archive_listing_protocol::decode(&bytes, path, internal)
}

/// With `patience`, a slot still held after that long is an error the caller works around.
fn admission(
    slot: &'static Mutex<()>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<MutexGuard<'static, ()>, CommandError> {
    let started = Instant::now();
    loop {
        checkpoint()?;
        match slot.try_lock() {
            Ok(slot) => return Ok(slot),
            // The slot guards no data: a panic that poisoned it left nothing to repair.
            Err(TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(TryLockError::WouldBlock)
                if patience.is_some_and(|patience| started.elapsed() >= patience) =>
            {
                return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock).into());
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}
pub(super) fn index(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let _slot = admission(&SEARCH_SLOT, patience, checkpoint)?;
    let executable = executable()?;
    index_in(&executable, path, secret, DEADLINE, checkpoint)
}
pub(super) fn index_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    deadline: Duration,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let mut command = Command::new(executable);
    command
        .arg(crate::utils::archive_listing_protocol::HANDLE_FLAG)
        .arg(archive_listing_protocol::INDEX_MODE)
        .arg(path)
        .arg("");
    let bytes = confined(command, path, secret, deadline, checkpoint)?;
    archive_listing_protocol::decode_index(&bytes, path, checkpoint)
}
/// Checks the remembered password on the navigation slot: the user waits for it.
pub(super) fn verify(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<(), CommandError> {
    let _slot = admission(&SLOT, patience, checkpoint)?;
    verify_in(&executable()?, path, secret, checkpoint)
}

pub(super) fn verify_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<(), CommandError> {
    let mut command = Command::new(executable);
    command
        .arg(crate::utils::archive_listing_protocol::HANDLE_FLAG)
        .arg(archive_listing_protocol::VERIFY_MODE)
        .arg(path)
        .arg("");
    let bytes = confined(command, path, secret, DEADLINE, checkpoint)?;
    archive_listing_protocol::decode_index(&bytes, path, checkpoint).map(drop)
}
fn executable() -> Result<std::path::PathBuf, CommandError> {
    #[cfg(feature = "test-support")]
    if let Some(path) = super::archive_workers::listing_override() {
        return Ok(path);
    }
    Ok(std::env::current_exe()
        .map_err(|_| failed())?
        .with_file_name("oxyde-archive-list-worker.exe"))
}
fn confined(
    command: Command,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    deadline: Duration,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<u8>, CommandError> {
    checkpoint()?;
    let source = crate::platform::platform().retain_archive_source(path)?;
    let mut request = zeroize::Zeroizing::new(Vec::new());
    oxyde_archive_protocol::utils::archive_password::send(&mut *request, secret)
        .map_err(|_| failed())?;
    super::windows_preview_worker::supervise_source_with_input(
        command,
        &source.file,
        deadline,
        MEMORY_BYTES,
        archive_listing_protocol::MAX_REPLY,
        &request,
        checkpoint,
    )
    .map_err(|error| {
        log::warn!("Confined archive metadata worker failed: {error}");
        match error.kind() {
            std::io::ErrorKind::Interrupted => CommandError::IoError(error.to_string()),
            std::io::ErrorKind::TimedOut => CommandError::ArchiveError(
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::Seconds,
                    limit: deadline.as_secs(),
                }
                .to_string(),
            ),
            std::io::ErrorKind::FileTooLarge => {
                CommandError::ArchiveError(ArchiveListingFailure::MetadataLimit.to_string())
            }
            _ => failed(),
        }
    })
}
#[cfg(feature = "test-support")]
pub(super) fn supervise_index(
    command: Command,
    path: &Path,
    deadline: Duration,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let bytes = super::windows_preview_worker::supervise_checked(
        command,
        deadline,
        MEMORY_BYTES,
        archive_listing_protocol::MAX_REPLY,
        "Archive search index timed out",
        checkpoint,
    )
    .map_err(|error| {
        if error.kind() == std::io::ErrorKind::Interrupted {
            return CommandError::IoError(error.to_string());
        }
        log::warn!("Archive search worker failed: {error}");
        match error.kind() {
            std::io::ErrorKind::TimedOut => CommandError::ArchiveError(
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::Seconds,
                    limit: deadline.as_secs(),
                }
                .to_string(),
            ),
            std::io::ErrorKind::FileTooLarge => {
                CommandError::ArchiveError(ArchiveListingFailure::MetadataLimit.to_string())
            }
            _ => failed(),
        }
    })?;
    archive_listing_protocol::decode_index(&bytes, path, checkpoint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepared_worker_then_lists_an_archive() {
        let folder = tempfile::tempdir().unwrap();
        let worker = folder.path().join("worker.exe");
        let built = super::super::built_binary::path("oxyde-archive-list-worker");
        std::fs::copy(built, &worker).unwrap();
        let archive = folder.path().join("empty.zip");
        // The end of central directory of a ZIP without entries.
        std::fs::write(&archive, [b"PK\x05\x06".as_slice(), &[0; 18]].concat()).unwrap();
        warm_in(&worker, &|| Ok(())).unwrap();
        let listed = run_in(&worker, &archive, None, "", DEADLINE, &|| Ok(()));
        super::super::windows_worker_sandbox::release_runtimes_from(folder.path());
        assert!(listed.unwrap().is_empty());
    }

    // Both tests check the availability of the same process-wide slots.
    static ADMISSION_TEST: Mutex<()> = Mutex::new(());
    #[test]
    fn cancellation_interrupts_search_admission_while_navigation_slot_stays_available() {
        let _test = ADMISSION_TEST.lock().unwrap();
        let slot = SEARCH_SLOT.lock().unwrap();
        assert!(SLOT.try_lock().is_ok());
        let calls = std::cell::Cell::new(0);
        let checkpoint = || {
            calls.set(calls.get() + 1);
            if calls.get() > 2 {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "cancelled",
                ))
            } else {
                Ok(())
            }
        };
        assert!(admission(&SEARCH_SLOT, None, &checkpoint).is_err());
        assert_eq!(calls.get(), 3);
        drop(slot);
        assert!(admission(&SEARCH_SLOT, None, &|| Ok(())).is_ok());
    }
    #[test]
    fn a_panic_while_holding_a_slot_does_not_close_it_for_good() {
        static POISONED: Mutex<()> = Mutex::new(());
        let _ = std::thread::spawn(|| {
            let _slot = POISONED.lock().unwrap();
            panic!("handler panic");
        })
        .join();
        assert!(POISONED.is_poisoned());
        assert!(admission(&POISONED, None, &|| Ok(())).is_ok());
    }
    #[test]
    fn a_bounded_wait_gives_a_busy_slot_up() {
        static BUSY: Mutex<()> = Mutex::new(());
        let slot = BUSY.lock().unwrap();
        let bounded = || admission(&BUSY, Some(Duration::from_millis(50)), &|| Ok(()));
        let started = Instant::now();
        assert!(bounded().is_err());
        assert!((50..5_000).contains(&started.elapsed().as_millis()));
        drop(slot);
        assert!(bounded().is_ok());
    }
    #[test]
    fn a_listing_the_user_left_stops_waiting_for_the_navigation_slot() {
        let _test = ADMISSION_TEST.lock().unwrap();
        let slot = SLOT.lock().unwrap();
        let left = || Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "left"));
        let started = std::time::Instant::now();
        assert!(run(Path::new(r"C:\absent.zip"), None, "", true, &left).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(slot);
    }
}
