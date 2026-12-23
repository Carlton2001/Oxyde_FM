//! What tells that an archive is still the file an index was read from.
use crate::models::transaction::HistoryFileIdentity;
use crate::platform::platform;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A change made this soon after another may carry the same date: the clock of a file
/// system has its own step, two seconds at worst.
const STEP: Duration = Duration::from_secs(2);

/// One volume, the archive itself when it is not split.
#[derive(PartialEq, Eq)]
struct Volume {
    path: PathBuf,
    identity: HistoryFileIdentity,
    length: u64,
    modified: SystemTime,
    /// Moved by every write, and by the dates a program sets back.
    changed: SystemTime,
}

/// Every volume of an archive, in order: one that appears, leaves or changes is a change.
#[derive(PartialEq, Eq)]
pub(super) struct Stamp(Vec<Volume>);

impl Stamp {
    /// None when a volume cannot be read, or cannot be proved unchanged later: on a
    /// server, or on a file system without change times or lasting identifiers.
    pub(super) fn of(archive: &Path) -> Option<Self> {
        Self::open(archive).map(|(stamp, _)| stamp)
    }

    /// The stamp to read an archive under, with its volumes held: only once their last
    /// change is old enough for the next one to show.
    pub(super) fn settled(archive: &Path) -> Option<(Self, Vec<File>)> {
        let now = SystemTime::now();
        Self::open(archive).filter(|(stamp, _)| {
            stamp.0.iter().all(|volume| {
                now.duration_since(volume.changed)
                    .is_ok_and(|age| age > STEP)
            })
        })
    }

    /// The volumes as they are now, held open.
    pub(super) fn open(archive: &Path) -> Option<(Self, Vec<File>)> {
        crate::utils::archive_volumes::rar_volumes(archive)
            .into_iter()
            .map(|path| {
                if platform().is_network_path(&path) {
                    return None;
                }
                let file = platform().open_archive_source(&path, false).ok()?;
                let identity = HistoryFileIdentity::from_file(&file).ok()?;
                if identity.follows_path() {
                    return None;
                }
                let metadata = file.metadata().ok()?;
                let volume = Volume {
                    path,
                    identity,
                    length: metadata.len(),
                    modified: metadata.modified().ok()?,
                    changed: platform().file_changed(&file).ok()??,
                };
                Some((volume, file))
            })
            .collect::<Option<(Vec<_>, Vec<_>)>>()
            .map(|(volumes, files)| (Self(volumes), files))
    }
}
