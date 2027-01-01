//! Whether a transfer fits in the free space of its volumes, compared once it is planned and
//! before its first effect. A copy that would have fitted is never stopped: what is uncertain
//! counts for nothing here, and a volume that fills up on the way asks the same question
//! (`failures`).
use super::promises::Promises;
use super::questions::{FailedItem, FailedStep};
use super::{FileOpType, FileOperation, FileOperationManager};
use crate::models::error::NotEnoughSpace;
use crate::platform::{platform, VolumeSpace};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a volume has to tell its free space. The copy starts without it afterwards.
const PATIENCE: Duration = Duration::from_secs(5);
const WATCH: Duration = Duration::from_millis(50);
/// How long a transfer larger than the free space may be counted file by file.
const COUNTING: Duration = Duration::from_secs(20);
/// A smaller file may fit beside its name, as in the file table of NTFS.
const SMALL: u64 = 4096;
/// A smaller file is not worth telling the other operations.
const PROMISED: u64 = 1 << 20;
/// How long what they are told may take to count: the rest is left out.
const PROMISING: Duration = Duration::from_millis(300);

/// A file that a transfer is about to write.
pub(super) struct Incoming<'a> {
    pub(super) source: PathBuf,
    /// The volume of its source, as its identity names it, when it is already known.
    pub(super) volume: Option<u64>,
    pub(super) size: u64,
    pub(super) destination: &'a Path,
    /// It takes the place of a file, which stays until it is written.
    pub(super) replaces: bool,
}

/// Where a transfer writes.
pub(super) struct Target<'a> {
    pub(super) op: &'a Arc<Mutex<FileOperation>>,
    pub(super) folder: &'a Path,
    /// The folders below on another volume.
    pub(super) mounted: Vec<PathBuf>,
    pub(super) is_move: bool,
}

/// What a volume holds more once files are written.
#[derive(Default)]
pub(super) struct Filling {
    used: i128,
    most: u64,
}

impl Filling {
    /// Writes `size` bytes, then gives back those `freed`.
    pub(super) fn write(&mut self, size: u64, freed: u64) {
        self.used += i128::from(size);
        self.most = self.most.max(u64::try_from(self.used).unwrap_or(0));
        self.used -= i128::from(freed);
    }

    /// The most it holds more on the way.
    pub(super) fn most(&self) -> u64 {
        self.most
    }
}

/// A volume that receives files.
struct Receiving {
    volume: u64,
    folder: PathBuf,
    free: u64,
    /// What other operations still write there.
    promised: u64,
    /// What the files take for sure, which decides, and as far as is known, which is told.
    least: Filling,
    likely: Filling,
}

impl Target<'_> {
    /// Waits until the `files`, of `total` bytes and in the order they are written, fit in
    /// their volumes, or the user goes on anyway. An error when nobody makes that room.
    pub(super) fn make_room<'f, I: Iterator<Item = Incoming<'f>>>(
        &self,
        total: u64,
        files: impl Fn() -> I,
    ) -> Result<(), String> {
        while let Some(missing) = self.missing(total, &files)? {
            let known = self.op.lock().unwrap().questions.room_made();
            let source = files().next().map(|file| file.source);
            let waiting = Waiting::expected(known);
            ask(self.op, missing, source, self.folder, waiting, &|| false)?;
        }
        let promises = {
            let locked = self.op.lock().unwrap();
            // What the user goes on with anyway may take less than it seems.
            total >= PROMISED && !locked.questions.insists() && locked.promises.matter()
        };
        if promises {
            let volumes = self.promised(files());
            self.op.lock().unwrap().promises.make(volumes);
        }
        Ok(())
    }

    /// The bytes that `files` take for sure on each volume.
    fn promised<'f>(&self, files: impl Iterator<Item = Incoming<'f>>) -> HashMap<u64, u64> {
        let started = Instant::now();
        let mut known = Known::default();
        let mut volumes = HashMap::<u64, i128>::new();
        for file in files.filter(|file| file.size >= PROMISED) {
            if started.elapsed() > PROMISING {
                break;
            }
            if let Some(weight) = self.weigh(&file, &mut known) {
                let promised = volumes.entry(weight.space.volume).or_default();
                *promised += i128::from(weight.written) - i128::from(weight.freed);
            }
        }
        let volumes = volumes.into_iter();
        volumes
            .filter_map(|(volume, bytes)| Some((volume, u64::try_from(bytes).ok()?)))
            .collect()
    }

    /// What `file` takes in its volume. None when the volume tells nothing sure.
    fn weigh(&self, file: &Incoming, known: &mut Known) -> Option<Weight> {
        let folder = file.destination.parent()?;
        let space = self.place(folder, &mut known.places);
        let space = space.filter(|space| !space.compresses)?;
        let volume = match file.volume {
            Some(named) => *known
                .origins
                .entry(named)
                .or_insert_with(|| origin(&file.source).or(Some(named))),
            None => origin(&file.source),
        };
        let same = volume == Some(space.volume);
        Some(Weight {
            written: if same && (self.is_move || space.shares_blocks) {
                0
            } else {
                content(&space, &file.source, file.size)
            },
            freed: if file.replaces {
                given_back(file.destination)
            } else {
                0
            },
            renamed: self.is_move && same,
            space,
        })
    }

    /// What the first volume without enough room lacks.
    fn missing<'f, I: Iterator<Item = Incoming<'f>>>(
        &self,
        total: u64,
        files: impl Fn() -> I,
    ) -> Result<Option<NotEnoughSpace>, String> {
        if total == 0 || self.op.lock().unwrap().questions.insists() {
            return Ok(None);
        }
        let mut lacks = false;
        let mounted = self.mounted.iter().map(PathBuf::as_path);
        for folder in std::iter::once(self.folder).chain(mounted) {
            FileOperationManager::archive_checkpoint(self.op)?;
            lacks |= asked(self.op, folder, space).is_some_and(|space| {
                let promised = Promises::of_others(self.op, space.volume);
                short(space, total.saturating_add(promised))
            });
        }
        if !lacks {
            return Ok(None);
        }
        let started = Instant::now();
        let mut counted = Known::default();
        let mut volumes: Vec<Receiving> = Vec::new();
        // A move renames first, which only gives room back.
        for renaming in [true, false].into_iter().skip(usize::from(!self.is_move)) {
            for file in files() {
                FileOperationManager::archive_checkpoint(self.op)?;
                if started.elapsed() > COUNTING {
                    log::info!("Too many files to compare with the free space: copying");
                    return Ok(None);
                }
                let weight = self.weigh(&file, &mut counted);
                let Some(weight) = weight.filter(|weight| weight.renamed == renaming) else {
                    continue;
                };
                let (space, size) = (weight.space, weight.written);
                let known = volumes.iter().position(|it| it.volume == space.volume);
                let known = known.unwrap_or_else(|| {
                    volumes.push(Receiving {
                        volume: space.volume,
                        folder: file.destination.parent().unwrap_or(self.folder).into(),
                        free: space.free,
                        promised: Promises::of_others(self.op, space.volume),
                        least: Filling::default(),
                        likely: Filling::default(),
                    });
                    volumes.len() - 1
                });
                let volume = &mut volumes[known];
                volume.likely.write(size, weight.freed);
                let sure = if size < SMALL { 0 } else { size };
                volume.least.write(sure, weight.freed);
            }
        }
        let mut volumes = volumes.iter();
        let full = volumes.find(|it| it.least.most().saturating_add(it.promised) > it.free);
        Ok(full.map(|it| {
            let room = (it.free, it.promised);
            lacking(self.op, &it.folder, it.likely.most(), room)
        }))
    }

    /// The room in `folder`, which may still have to be created in the one holding it.
    fn place(
        &self,
        folder: &Path,
        places: &mut HashMap<PathBuf, Option<VolumeSpace>>,
    ) -> Option<VolumeSpace> {
        if let Some(space) = places.get(folder) {
            return *space;
        }
        let above = folder.parent().filter(|_| folder != self.folder);
        let space = match above {
            Some(above) if folder.symlink_metadata().is_err() => self.place(above, places),
            _ => space(folder),
        };
        places.insert(folder.to_path_buf(), space);
        space
    }
}

/// What is known of the volumes met so far.
#[derive(Default)]
struct Known {
    places: HashMap<PathBuf, Option<VolumeSpace>>,
    origins: HashMap<u64, Option<u64>>,
}

struct Weight {
    space: VolumeSpace,
    written: u64,
    /// By the file it replaces, once written.
    freed: u64,
    renamed: bool,
}

/// Refuses the moves of the history, each file with where it goes back to or goes again, when
/// their volume surely lacks the room. `from` and `to` are the folders holding them all.
pub(crate) fn room_to_move(
    files: &[(&Path, &Path)],
    from: &[&Path],
    to: &[&Path],
) -> Result<(), NotEnoughSpace> {
    let op = FileOperation::new(FileOpType::Move, Vec::new(), None, None);
    let op = Arc::new(Mutex::new(op));
    let volume = |folder: &&Path| asked(&op, folder, space).map(|space| space.volume);
    let origins: Vec<_> = from.iter().map(volume).collect();
    let mut volumes = origins.iter().copied().chain(to.iter().map(volume));
    let first = volumes.next().flatten();
    // Inside one volume, all is renamed.
    if first.is_none() || volumes.all(|volume| volume == first) {
        return Ok(());
    }
    let started = Instant::now();
    let mut sizes = Vec::with_capacity(files.len());
    for (source, _) in files {
        if started.elapsed() > COUNTING {
            return Ok(());
        }
        sizes.push(source.symlink_metadata().map_or(0, |found| found.len()));
    }
    let (Some(folder), others) = (to.first(), to.iter().skip(1)) else {
        return Ok(());
    };
    let target = Target {
        op: &op,
        folder,
        mounted: others.map(|folder| folder.to_path_buf()).collect(),
        is_move: true,
    };
    let origin = |source: &Path| {
        let mut holding = from.iter().zip(&origins);
        holding.find_map(|(folder, volume)| source.starts_with(folder).then_some(*volume)?)
    };
    let missing = target.missing(sizes.iter().sum(), || {
        let files = files.iter().zip(&sizes);
        files.map(|((source, destination), size)| Incoming {
            source: source.to_path_buf(),
            volume: origin(source),
            size: *size,
            destination,
            replaces: false,
        })
    });
    match missing {
        Ok(Some(missing)) => Err(missing),
        _ => Ok(()),
    }
}

/// Whether a volume has fewer than `bytes`, where they take their size.
fn short(space: VolumeSpace, bytes: u64) -> bool {
    !space.compresses && bytes > space.free
}

/// What an archive is about to write, counted entry by entry.
#[derive(Debug, Default)]
pub struct Announced {
    least: u64,
    likely: u64,
    begun: bool,
}

impl Announced {
    pub fn add(&mut self, size: u64) {
        self.likely = self.likely.saturating_add(size);
        if size >= SMALL {
            self.least = self.least.saturating_add(size);
        }
    }

    /// Some of it is written: the free space no longer compares with the whole.
    pub fn begin(&mut self) {
        self.begun = true;
    }

    /// Refused when `folder` surely lacks the room for it.
    pub fn check(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        folder: &Path,
    ) -> Result<(), NotEnoughSpace> {
        let then = {
            let locked = op.lock().unwrap();
            if self.least == 0 || self.begun || locked.questions.insists() {
                return Ok(());
            }
            locked.brought_into.clone()
        };
        let first = asked(op, folder, space);
        let then = then.and_then(|folder| Some((asked(op, &folder, space)?, folder)));
        // Copied from there on the same volume, all of it is written twice.
        let twice = matches!((&first, &then), (Some(first), Some((then, _)))
            if first.volume == then.volume && !first.shares_blocks);
        let times = if twice { 2 } else { 1 };
        let first = first.map(|space| (space, folder.to_path_buf(), times));
        let then = then.map(|(space, folder)| (space, folder, 1));
        for (space, folder, times) in first.into_iter().chain(then) {
            let promised = Promises::of_others(op, space.volume);
            let least = self.least.saturating_mul(times);
            if short(space, least.saturating_add(promised)) {
                let likely = self.likely.saturating_mul(times);
                return Err(lacking(op, &folder, likely, (space.free, promised)));
            }
        }
        Ok(())
    }
}

impl FileOperationManager {
    /// What `with_room` recognizes when `error` tells that the volume of `folder` filled up.
    /// How much is missing is not known: what was written is about to be removed.
    pub fn stopped_by(
        op: &Arc<Mutex<FileOperation>>,
        folder: &Path,
        error: &std::io::Error,
    ) -> String {
        if full(error) {
            lacking(op, folder, 0, (0, 0)).to_string()
        } else {
            error.to_string()
        }
    }

    /// Does `work`, which leaves nothing behind when it fails, again each time it lacked room
    /// (`Announced::check`, `stopped_by`) and the user made some, or when it found that its
    /// archive repeats a name (`FileOperation::repeated_names`), or has to go without a file it
    /// had begun (`FileOperation::begin_again`).
    pub fn with_room<T>(
        op: &Arc<Mutex<FileOperation>>,
        mut work: impl FnMut() -> Result<T, String>,
    ) -> Result<T, String> {
        let total = |op: &FileOperation| (op.total_files, op.total_bytes);
        let processed = |op: &FileOperation| (op.processed_files, op.processed_bytes);
        let before = {
            let locked = op.lock().unwrap();
            (total(&locked), processed(&locked))
        };
        loop {
            let error = match work() {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            let missing = NotEnoughSpace::from_message(&error);
            if missing.is_none() && ![NAMES_REPEATED, BEGIN_AGAIN].contains(&error.as_str()) {
                return Err(error);
            }
            let (known, destination) = {
                let mut locked = op.lock().unwrap();
                locked.restart_progress();
                (locked.total_files, locked.total_bytes) = before.0;
                (locked.processed_files, locked.processed_bytes) = before.1;
                locked.speed_sample_bytes = locked.processed_bytes;
                (
                    locked.questions.room_made(),
                    locked.requested_destination.clone(),
                )
            };
            let Some(missing) = missing else {
                continue;
            };
            let destination = destination.unwrap_or_default();
            // `stopped_by` tells no amounts.
            let waiting = Waiting {
                known,
                anyway: missing.amounts.is_some(),
            };
            ask(op, missing, None, &destination, waiting, &|| false)?;
        }
    }
}

/// Ends the decoding of an archive that gives a name twice: only the last member of each name
/// is to be written, which takes reading it whole first.
const NAMES_REPEATED: &str = "The archive repeats a name";

/// Ends the writing of an archive that holds part of a file left out.
const BEGIN_AGAIN: &str = "The archive is written again without a file";

impl FileOperation {
    /// The error that has the new archive written again, without what is left out.
    pub fn begin_again() -> std::io::Error {
        std::io::Error::other(BEGIN_AGAIN)
    }

    pub fn begins_again(error: &std::io::Error) -> bool {
        error.to_string() == BEGIN_AGAIN
    }

    /// Whether the archive `path` is known to give a name twice.
    pub fn repeats_names(&self, path: &Path) -> bool {
        self.archives_repeating_names.iter().any(|it| it == path)
    }

    /// The error that has the archive `path`, which gives a name twice, decoded again.
    pub fn repeated_names(&mut self, path: &Path) -> std::io::Error {
        self.archives_repeating_names.push(path.to_path_buf());
        std::io::Error::other(NAMES_REPEATED)
    }
}

/// Whether the volume, or what the user may write there, is full.
pub(super) fn full(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    matches!(error.kind(), StorageFull | QuotaExceeded)
}

/// Waits until the user has made some room on the volume of `folder`, which filled up, enough
/// for the file `source` of `size` bytes at least. An error when nobody does.
pub(super) fn refill(
    op: &Arc<Mutex<FileOperation>>,
    folder: &Path,
    (source, size): (&Path, u64),
    mut known: u64,
    stopped: &dyn Fn() -> bool,
) -> Result<(), String> {
    loop {
        let missing = filled(op, folder);
        let waiting = Waiting::full(known);
        ask(op, missing, Some(source.into()), folder, waiting, stopped)?;
        if op.lock().unwrap().questions.insists() {
            return Ok(());
        }
        let now = asked(op, folder, space);
        if now.is_none_or(|space| !short(space, content(&space, source, size))) {
            return Ok(());
        }
        known = op.lock().unwrap().questions.room_made();
    }
}

/// What a volume that filled up lacks for the rest of its transfer.
pub(super) fn filled(op: &Arc<Mutex<FileOperation>>, folder: &Path) -> NotEnoughSpace {
    let left = {
        let locked = op.lock().unwrap();
        locked.total_bytes.saturating_sub(locked.processed_bytes)
    };
    match asked(op, folder, space).filter(|space| !space.compresses) {
        Some(space) => lacking(op, folder, left, (space.free, 0)),
        None => lacking(op, folder, 0, (0, 0)),
    }
}

/// The report about the volume of `folder`, which names it, with the bytes it has free and
/// those promised to other operations.
fn lacking(
    op: &Mutex<FileOperation>,
    folder: &Path,
    needed: u64,
    (free, promised): (u64, u64),
) -> NotEnoughSpace {
    let mount = asked(op, folder, |folder| {
        // It may still have to be created.
        let mut above = folder.ancestors();
        above.find_map(|folder| platform().volumes().mounted_at(folder))
    });
    let missing = NotEnoughSpace::beside(folder, needed, free, promised);
    missing.mounted(mount.as_deref())
}

/// What a question about a volume without enough room depends on.
pub(super) struct Waiting {
    /// The answers the operation had when it noticed.
    known: u64,
    /// The user may go on anyway.
    anyway: bool,
}

impl Waiting {
    /// Nothing is written yet: some servers compress without telling.
    fn expected(known: u64) -> Self {
        Self {
            known,
            anyway: true,
        }
    }

    /// A volume that is full, or whose free space can be relied on.
    pub(super) fn full(known: u64) -> Self {
        Self {
            known,
            anyway: false,
        }
    }
}

/// Waits for the user to make the room `missing` on the volume of `destination`, unless they
/// answered since the operation noticed it. An error when nobody does, or when the operation
/// stops.
pub(super) fn ask(
    op: &Arc<Mutex<FileOperation>>,
    missing: NotEnoughSpace,
    source: Option<PathBuf>,
    destination: &Path,
    waiting: Waiting,
    stopped: &dyn Fn() -> bool,
) -> Result<(), String> {
    let message = missing.to_string();
    let since = Instant::now();
    let (questions, cancel, paused, item) = {
        let locked = op.lock().unwrap();
        let step = match locked.op_type {
            FileOpType::Move => FailedStep::Move,
            FileOpType::Extract => FailedStep::Extraction,
            _ => FailedStep::Copy,
        };
        let source = source.map(|source| locked.shown(&source));
        // The private view of an archive says nothing to the user.
        let viewed = !locked.archive_path_mappings.is_empty();
        let source = source.filter(|_| !viewed);
        let requested = locked.requested_destination.clone().filter(|_| viewed);
        let item = FailedItem {
            question: 0,
            step,
            source: source
                .or_else(|| locked.sources.first().cloned())
                .unwrap_or_default(),
            destination: requested.unwrap_or_else(|| destination.to_path_buf()),
            cause: message.clone(),
            others: false,
            retry: true,
            anyway: waiting.anyway,
            administrator: false,
            skips_trash: false,
            names: Vec::new(),
            count: 0,
        };
        (
            locked.questions.clone(),
            locked.cancel_flag.clone(),
            locked.paused_total,
            item,
        )
    };
    log::warn!("Waiting for room: {message}");
    let stopped = || cancel.load(Ordering::Relaxed) || stopped();
    let made = questions.ask_for_room(item, waiting.known, &stopped);
    op.lock().unwrap().waited(since, paused);
    made.ok_or(message)
}

/// The bytes that the content of `source` takes in its copy.
fn content(space: &VolumeSpace, source: &Path, size: u64) -> u64 {
    if space.keeps_holes {
        let occupied = platform().volumes().occupied(source);
        occupied.map_or(size, |occupied| occupied.min(size))
    } else {
        size
    }
}

/// The most that the file replaced at `path` can give back.
fn given_back(path: &Path) -> u64 {
    let size = path.symlink_metadata().map_or(0, |found| found.len());
    size.max(platform().volumes().occupied(path).unwrap_or(0))
}

/// The volume of a source, as its folder tells it: Btrfs numbers each of its subvolumes.
fn origin(source: &Path) -> Option<u64> {
    Some(space(source.parent()?)?.volume)
}

fn space(folder: &Path) -> Option<VolumeSpace> {
    #[cfg(test)]
    if let Some(space) = pretended::space(folder) {
        return space;
    }
    platform().volumes().space(folder)
}

/// What the volume of `folder` tells, without waiting longer for a server than the user would.
fn asked<T: Send + 'static>(
    op: &Mutex<FileOperation>,
    folder: &Path,
    tell: fn(&Path) -> Option<T>,
) -> Option<T> {
    let cancel = op.lock().unwrap().cancel_flag.clone();
    patiently(&cancel, folder, tell)
}

fn patiently<T: Send + 'static>(
    cancel: &AtomicBool,
    folder: &Path,
    tell: fn(&Path) -> Option<T>,
) -> Option<T> {
    let (answer, answers) = std::sync::mpsc::channel();
    let asked = folder.to_path_buf();
    std::thread::Builder::new()
        .name("volume-space".into())
        .spawn(move || {
            let _ = answer.send(tell(&asked));
        })
        .ok()?;
    let started = Instant::now();
    loop {
        match answers.recv_timeout(WATCH) {
            Ok(told) => return told,
            Err(RecvTimeoutError::Timeout)
                if started.elapsed() < PATIENCE && !cancel.load(Ordering::Relaxed) => {}
            Err(_) => {
                log::info!("Free space not told in time: {}", folder.display());
                return None;
            }
        }
    }
}

/// Folders of this computer whose volume tells what a test wants.
#[cfg(test)]
pub(super) mod pretended {
    use crate::platform::VolumeSpace;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static VOLUMES: Mutex<Vec<(PathBuf, Option<VolumeSpace>)>> = Mutex::new(Vec::new());
    /// Folders where a file that exceeds this size fails, with this code unless it is for lack
    /// of room.
    static FULL: Mutex<Vec<(PathBuf, u64, Option<i32>)>> = Mutex::new(Vec::new());

    /// From here on, `folder` and what it holds are on a volume that tells `space`.
    pub(in crate::systems::file_ops) fn tell(folder: &Path, space: Option<VolumeSpace>) {
        let folder = std::fs::canonicalize(folder).unwrap();
        let mut volumes = VOLUMES.lock().unwrap();
        volumes.retain(|(known, _)| *known != folder);
        volumes.push((folder, space));
    }

    /// From here on, no file of `folder` can exceed `size`, for lack of room.
    pub(in crate::systems::file_ops) fn fill(folder: &Path, size: u64) {
        refuse(folder, size, None);
    }

    /// As `fill`, for the reason `code` tells.
    pub(in crate::systems::file_ops) fn refuse(folder: &Path, size: u64, code: Option<i32>) {
        let folder = std::fs::canonicalize(folder).unwrap();
        let mut full = FULL.lock().unwrap();
        full.retain(|(known, ..)| *known != folder);
        full.push((folder, size, code));
    }

    /// What the system answers once `bytes` are written in the file `path`.
    pub(in crate::systems::file_ops) fn written(path: &Path, bytes: u64) -> std::io::Result<()> {
        let full = FULL.lock().unwrap();
        let refused = full
            .iter()
            .find(|(folder, size, _)| path.starts_with(folder) && bytes > *size);
        match refused {
            Some((_, _, Some(code))) => Err(std::io::Error::from_raw_os_error(*code)),
            Some(_) => Err(std::io::ErrorKind::StorageFull.into()),
            None => Ok(()),
        }
    }

    pub(super) fn space(folder: &Path) -> Option<Option<VolumeSpace>> {
        let folder = std::fs::canonicalize(folder).ok()?;
        let volumes = VOLUMES.lock().unwrap();
        let holding = volumes
            .iter()
            .filter(|(known, _)| folder.starts_with(known));
        let deepest = holding.max_by_key(|(known, _)| known.components().count())?;
        Some(deepest.1)
    }
}

#[cfg(test)]
#[path = "tests/space.rs"]
mod tests;
