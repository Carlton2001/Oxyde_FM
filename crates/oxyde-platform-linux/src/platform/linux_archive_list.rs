//! Parent side of archive navigation and search indexes: parsers run in a confined
//! worker, which sees only the archive. Its reply is untrusted metadata.
use super::linux_sandbox::Profile;
use super::linux_worker::Worker;
use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind, ArchiveListingFailure};
use crate::models::{CommandError, FileEntry};
use crate::utils::archive_listing_protocol::{
    Listed, INDEX_FLAG, LISTED_FLAG, LIST_FLAG, VERIFY_FLAG,
};
use crate::utils::{archive::ArchiveFormat, archive_listing_protocol};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

const MEMORY_BYTES: u64 = 512 * 1024 * 1024;
pub const DEADLINE: Duration = Duration::from_secs(120);
// Independent admissions: a long search never delays navigation.
static SLOT: Mutex<()> = Mutex::new(());
static SEARCH_SLOT: Mutex<()> = Mutex::new(());

fn failed() -> CommandError {
    CommandError::ArchiveError(ArchiveListingFailure::WorkerFailed.to_string())
}

fn executable() -> Result<PathBuf, CommandError> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(path) = super::archive_workers::listing_override() {
        return Ok(path);
    }
    Ok(std::env::current_exe()
        .map_err(|_| failed())?
        .with_file_name("oxyde-archive-list-worker"))
}

/// With `patience`, a slot still held after that long is an error the caller works around.
fn admission(
    slot: &'static Mutex<()>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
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
                return Err(io::Error::from(io::ErrorKind::WouldBlock).into());
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// A listing the user left stops waiting and stops its worker, freeing the slot.
pub(super) fn list(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    internal: &str,
    with_index: bool,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Listed, CommandError> {
    let _slot = admission(&SLOT, None, checkpoint)?;
    let executable = executable()?;
    // The one member of a compressed file is renamed in its listing: no index to keep.
    if !with_index
        || matches!(
            ArchiveFormat::from_path(path),
            Some(ArchiveFormat::Stream(_))
        )
    {
        return list_in(&executable, path, secret, internal, DEADLINE, checkpoint).map(|entries| {
            Listed {
                entries,
                index: None,
            }
        });
    }
    listed_in(&executable, path, secret, internal, DEADLINE, checkpoint)
}

/// A folder with the index it was read from, for the listings that follow.
pub fn listed_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    internal: &str,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Listed, CommandError> {
    let bytes = confined(
        executable,
        LISTED_FLAG,
        Some(internal),
        path,
        secret,
        deadline,
        checkpoint,
    )?;
    archive_listing_protocol::decode_listed(bytes, path, internal)
}

pub(super) fn index(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let _slot = admission(&SEARCH_SLOT, patience, checkpoint)?;
    index_in(&executable()?, path, secret, DEADLINE, checkpoint)
}

/// Checks the remembered password on the navigation slot: the user waits for it.
pub(super) fn verify(
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    patience: Option<Duration>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let _slot = admission(&SLOT, patience, checkpoint)?;
    verify_in(&executable()?, path, secret, DEADLINE, checkpoint)
}

pub fn verify_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let bytes = confined(
        executable,
        VERIFY_FLAG,
        None,
        path,
        secret,
        deadline,
        checkpoint,
    )?;
    archive_listing_protocol::decode_index(&bytes, path, checkpoint).map(drop)
}

pub fn list_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    internal: &str,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let bytes = confined(
        executable,
        LIST_FLAG,
        Some(internal),
        path,
        secret,
        deadline,
        checkpoint,
    )?;
    archive_listing_protocol::decode(&bytes, path, internal)
        .map(|entries| stream_member(path, entries))
}

/// The sandbox names the document `source.gz`: restore the member's real name.
fn stream_member(path: &Path, mut entries: Vec<FileEntry>) -> Vec<FileEntry> {
    if let (Some(ArchiveFormat::Stream(_)), Some(name), [entry]) = (
        ArchiveFormat::from_path(path),
        crate::utils::archive::stream_member_name(path),
        entries.as_mut_slice(),
    ) {
        entry.path = path.join(&name).to_string_lossy().into_owned();
        entry.name = name;
    }
    entries
}

pub fn index_in(
    executable: &Path,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let bytes = confined(
        executable, INDEX_FLAG, None, path, secret, deadline, checkpoint,
    )?;
    archive_listing_protocol::decode_index(&bytes, path, checkpoint)
        .map(|entries| stream_member(path, entries))
}

fn confined(
    executable: &Path,
    flag: &str,
    internal: Option<&str>,
    path: &Path,
    secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    deadline: Duration,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<u8>, CommandError> {
    checkpoint()?;
    let reply = Worker::launch(
        executable,
        Profile::Codec,
        Some(path),
        MEMORY_BYTES,
        |command, source| {
            command.arg(flag);
            command.args(source);
            command.args(internal);
        },
    )
    .and_then(|mut worker| {
        let mut frame = Vec::new();
        oxyde_archive_protocol::utils::archive_password::send(&mut frame, secret)?;
        worker.send(&zeroize::Zeroizing::new(frame))?;
        Ok(worker)
    })
    .and_then(|mut worker| {
        worker.read_to_end_checked(
            archive_listing_protocol::MAX_REPLY,
            Instant::now() + deadline,
            checkpoint,
        )
    });
    reply.map_err(|error| {
        log::warn!("Confined archive metadata worker failed: {error}");
        match error.kind() {
            io::ErrorKind::Interrupted => CommandError::IoError(error.to_string()),
            io::ErrorKind::TimedOut => CommandError::ArchiveError(
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::Seconds,
                    limit: deadline.as_secs(),
                }
                .to_string(),
            ),
            io::ErrorKind::FileTooLarge => {
                CommandError::ArchiveError(ArchiveListingFailure::MetadataLimit.to_string())
            }
            io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied => {
                CommandError::IoError(error.to_string())
            }
            _ => failed(),
        }
    })
}
