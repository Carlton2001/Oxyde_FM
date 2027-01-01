//! From a device to a folder of the computer.
use super::asking::Stuck;
use super::names::local;
use super::{copying, failure, text, Devices, Run};
use crate::models::error::{
    COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE, MOVED_COPY_GONE, PORTABLE_DEVICE_GONE,
};
use crate::models::transaction::HistoryFileIdentity;
use crate::models::FileEntry;
use crate::platform::platform;
use crate::systems::copy_output::{with_sharing_retries, Output};
use crate::systems::copy_stages::CopyStage;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_ops::copy::Destinations;
use crate::systems::file_ops::decisions::{Decisions, Taken};
use crate::systems::file_ops::failures::{Asked, Failures};
use crate::systems::file_ops::left_out::{self, After};
use crate::systems::file_ops::questions::FailedStep;
use crate::systems::file_ops::retry::moved_folders;
use crate::systems::file_ops::space;
use crate::systems::file_ops::{device_conversion, FileOperationManager};
use crate::systems::given_names::{follow, on_disk, GivenNames, Reason};
use crate::systems::kept_handles::HandleRoom;
use crate::systems::path_parents::HeldParents;
use crate::utils::portable_path;
use std::fs::File;
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

/// A file to receive.
#[derive(Clone)]
struct Incoming {
    source: String,
    destination: PathBuf,
    size: u64,
    modified: u64,
    replace: bool,
}

struct Plan<'a> {
    decisions: &'a Decisions<'a>,
    /// Parents first, with where each goes.
    folders: Vec<(String, PathBuf)>,
    files: Vec<Incoming>,
    bytes: u64,
    given: GivenNames,
}

impl Plan<'_> {
    /// Takes `place` for the item `source`, a folder or not, or a free name beside it: when
    /// `both` are kept, or when another item of the transfer has it.
    fn choose(
        &self,
        run: &Run,
        places: &mut Destinations,
        (source, is_directory): (&Path, bool),
        place: &Path,
        both: bool,
    ) -> io::Result<PathBuf> {
        let mut take = |place: &Path| places.take(place, is_directory, &mut || run.checkpoint());
        if !both {
            if take(place)? {
                return Ok(place.to_path_buf());
            }
            run.op.lock().unwrap().numbered(source);
        }
        loop {
            let given = self
                .given
                .give(place, is_directory, Reason::KeptBoth, &mut on_disk)?;
            if take(&given)? {
                return Ok(given);
            }
        }
    }

    /// Adds `source` and all it holds. Where it goes, and whether something was left out.
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        places: &mut Destinations,
        source: FileEntry,
        mut root: PathBuf,
    ) -> io::Result<(PathBuf, bool)> {
        let mut skipped = false;
        let mut selected = true;
        // Whether the folder holding each item is new: nothing is taken there.
        let mut pending = vec![(source, root.clone(), false)];
        while let Some((entry, place, mut fresh)) = pending.pop() {
            run.checkpoint()?;
            run.found();
            let source = (Path::new(&entry.path), entry.is_dir);
            let taken = if fresh {
                Taken::Free
            } else {
                let existing = match on_disk(&place)? {
                    true => Some(place.symlink_metadata()?.is_dir()),
                    false => None,
                };
                self.decisions.taken(source.0, source.1, existing)?
            };
            match taken {
                Taken::Skip => {
                    skipped = true;
                    continue;
                }
                Taken::Clash => return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE)),
                _ => {}
            }
            let both = taken == Taken::KeepBoth;
            let destination = self.choose(run, places, source, &place, both)?;
            let named = destination != place;
            fresh |= named;
            if std::mem::take(&mut selected) {
                root.clone_from(&destination);
            }
            if entry.is_dir {
                let children = devices
                    .holding(&entry.path)?
                    .list(&entry.path, &run.cancel)?;
                pending.extend(children.into_iter().rev().map(|child| {
                    let destination = destination.join(local(&child.name));
                    self.given.plan(&destination);
                    (child, destination, fresh)
                }));
                if taken == Taken::Open {
                    // Already there, and its source stays.
                    skipped = true;
                } else {
                    self.folders.push((entry.path, destination));
                }
            } else {
                self.bytes += entry.size;
                self.files.push(Incoming {
                    source: entry.path,
                    destination,
                    size: entry.size,
                    modified: entry.modified,
                    replace: taken == Taken::Replace && !named,
                });
            }
        }
        Ok((root, skipped))
    }

    fn len(&self) -> usize {
        self.folders.len() + self.files.len()
    }

    /// The files that come from the folder `source`, and their size.
    fn below(&self, source: &str) -> (usize, u64) {
        let files = self.files.iter();
        let below = files.filter(|file| portable_path::is_within(&file.source, source));
        below.fold((0, 0), |(count, size), file| (count + 1, size + file.size))
    }

    /// Goes on without the folder `source`, nor what comes from it. Another folder of this name
    /// is tried in its turn.
    fn leave(&mut self, source: &str) {
        let kept = |path: &str| !portable_path::is_within(path, source);
        self.folders.retain(|(path, _)| kept(path));
        self.files.retain(|file| kept(&file.source));
    }

    /// The folder planned as `folder` is called `renamed`: what it is to hold follows.
    fn renamed(&mut self, folder: &Path, renamed: &Path) {
        let folders = self.folders.iter_mut().map(|(_, place)| place);
        let files = self.files.iter_mut().map(|file| &mut file.destination);
        for place in folders.chain(files) {
            follow(place, folder, renamed);
        }
    }
}

pub(super) fn run(
    run: &Run,
    sources: Vec<PathBuf>,
    target: &Path,
    is_move: bool,
    decisions: &Decisions,
) -> Result<(), String> {
    let tree = DestinationTree::counted_in(target, Arc::new(HandleRoom::unbounded()))
        .map_err(|error| format!("Cannot hold destination {target:?}: {error}"))?;
    let target = tree.path().to_path_buf();
    let mut devices = Devices::default();
    let (retried, suffix) = {
        let op = run.op.lock().unwrap();
        (op.folders.clone(), op.copy_name_suffix.clone())
    };
    let rules = platform().file_name_rules(tree.directory());
    let given = GivenNames::new(&suffix, rules.map_err(|error| error.to_string())?);
    let mut plan = Plan {
        decisions,
        folders: Vec::new(),
        files: Vec::new(),
        bytes: 0,
        given: given.clone(),
    };
    let settles = |path: &Path| given.gave(path);
    let mut places = Destinations::new(&target, &settles).map_err(|error| error.to_string())?;
    // Those a move was emptying before its retry.
    let mut emptied: Vec<String> = Vec::new();
    for source in &sources {
        if let Some((_, name)) = portable_path::split(text(source)) {
            let folder = target.join(retried.get(source).map_or(Path::new(""), PathBuf::as_path));
            plan.given.plan(&folder.join(local(&name)));
        }
    }
    for source in &sources {
        let reading = || format!("Cannot read {source:?}");
        let entry = devices
            .holding(text(source))
            .and_then(|device| device.entry(text(source)))
            .map_err(|error| failure(error, reading))?;
        let folder = retried.get(source).cloned().unwrap_or_default();
        let destination = target.join(&folder).join(local(&entry.name));
        for (path, _) in moved_folders(source, &destination, &folder) {
            let path = text(&path).to_owned();
            if !emptied.contains(&path) {
                emptied.push(path);
            }
        }
        let (planned, is_dir) = (plan.len(), entry.is_dir);
        let (destination, skipped) = plan
            .add(run, &mut devices, &mut places, entry, destination)
            .map_err(|error| failure(error, reading))?;
        run.op.lock().unwrap().item_plan(
            source,
            destination,
            plan.len() - planned,
            skipped,
            is_move && is_dir,
        );
    }
    // No folder of the destination stays open while it changes.
    let mounted = std::mem::take(&mut places.mounted);
    drop(places);
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);
    let writing = space::Target {
        op: &run.op,
        folder: &target,
        mounted,
        // Nothing of a device is renamed here.
        is_move: false,
    };
    writing.make_room(plan.bytes, || {
        plan.files.iter().map(|file| space::Incoming {
            source: PathBuf::from(&file.source),
            volume: None,
            size: file.size,
            destination: &file.destination,
            replaces: file.replace,
        })
    })?;

    let another = |source: &str, taken: &Path, error: &io::Error| {
        let place = (Path::new(source), taken);
        FileOperationManager::another_name(&run.op, &given, place, error)
    };
    let failures = Failures::new(&run.op, &target, Some(tree.directory()), Asked::Room);
    let step = if is_move {
        FailedStep::Move
    } else {
        FailedStep::Copy
    };
    let mut index = 0;
    'folders: while let Some((source, mut folder)) = plan.folders.get(index).cloned() {
        index += 1;
        run.op
            .lock()
            .unwrap()
            .item_directory(Path::new(&source), false);
        loop {
            let record = &mut |created: &Path| {
                let op = &run.op;
                FileOperationManager::record_created_copy_directory(op, &tree, created, is_move)
            };
            let checkpoint = &mut || run.checkpoint();
            let made = if given.gave(&folder) {
                tree.reserve_copy_directory(&folder, checkpoint, record)
            } else {
                let made = tree.ensure_directory(&folder, checkpoint, record);
                made.map(|_| ())
            };
            let Err(error) = made else {
                break;
            };
            if let Some(next) = another(&source, &folder, &error) {
                plan.renamed(&folder, &next);
                folder = next;
                continue;
            }
            let what = || format!("Cannot create directory {folder:?}");
            let message = failure(io::Error::new(error.kind(), error.to_string()), what);
            let (files, size) = plan.below(&source);
            let stuck = Stuck {
                step,
                source: Path::new(&source),
                destination: &folder,
                reading: false,
                size,
            };
            if !run.again(&failures, &mut devices, stuck, error, message)? {
                // It counts for one, with all it was to hold.
                let mut operation = run.op.lock().unwrap();
                operation.total_files = operation.total_files.saturating_sub(files) + 1;
                drop(operation);
                plan.leave(&source);
                index -= 1;
                continue 'folders;
            }
        }
        run.op
            .lock()
            .unwrap()
            .item_directory(Path::new(&source), true);
    }
    let gone = || {
        let files = plan
            .files
            .iter()
            .map(|file| (Path::new(&file.source), file.destination.as_path()));
        run.op.lock().unwrap().device_left(files, &target);
        PORTABLE_DEVICE_GONE.to_string()
    };
    'files: for file in &plan.files {
        let source = Path::new(&file.source);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(source);
        let before = run.op.lock().unwrap().processed_bytes;
        let verified = run.stages.verified();
        let mut file = file.clone();
        let copied = loop {
            let Refused { error, by_device } =
                match receive(run, &mut devices, &tree, &file, is_move) {
                    Ok(copied) => break copied,
                    Err(refused) => refused,
                };
            run.op.lock().unwrap().processed_bytes = before;
            run.verified_again(verified);
            if let Some(next) = another(&file.source, &file.destination, &error) {
                file.destination = next;
                continue;
            }
            let mut what = copying(source, &file.destination)();
            let (mut kind, mut after) = (error.kind(), After::Stop);
            if by_device {
                what = device_conversion::explain(what, &error, source);
                after = left_out::after(&error, || devices.entry(&file.source).is_ok());
            } else if kind == io::ErrorKind::NotConnected {
                // A share that left, not the device.
                kind = io::ErrorKind::Other;
            }
            let message = failure(io::Error::new(kind, error.to_string()), || what);
            match after {
                // What the device does not give is only told: the rest comes meanwhile.
                After::Others => {
                    let mut operation = run.op.lock().unwrap();
                    let folder = left_out::folder_in(&target, &file.destination);
                    operation.leave_out(source, folder, file.size, message);
                    continue 'files;
                }
                After::Gone => return Err(gone()),
                After::Stop => {}
            }
            let stuck = Stuck {
                step,
                source,
                destination: &file.destination,
                reading: false,
                size: file.size,
            };
            // The device may have left with the destination.
            let again = run.again(&failures, &mut devices, stuck, error, message);
            if !again.map_err(|error| match error == PORTABLE_DEVICE_GONE {
                true => gone(),
                false => error,
            })? {
                continue 'files;
            }
        };
        let verified = run.stages.verified();
        let (hash, mut held) = (copied.hash.clone(), Some(copied));
        let mut tried = false;
        loop {
            // A copy leaves its source.
            if !is_move {
                break;
            }
            let again = std::mem::replace(&mut tried, true);
            let removed = match held.take() {
                Some(copied) => run.remove_moved(&mut devices, &file.source, &hash, None, &|| {
                    copied.at_its_destination()
                }),
                None => Err(io::Error::other(MOVED_COPY_GONE)),
            };
            let error = match removed {
                Ok(()) => break,
                // Removed, although the device had not said so.
                Err(error) if again && error.kind() == io::ErrorKind::NotFound => break,
                Err(error) => error,
            };
            if error.kind() == io::ErrorKind::NotConnected {
                return Err(gone());
            }
            if error.to_string() == MOVED_COPY_GONE {
                // Changed during a wait: the source is the only copy left.
                run.verified_again(verified);
                let folder = left_out::folder_in(&target, &file.destination);
                let mut operation = run.op.lock().unwrap();
                operation.copy_gone(source, &file.destination, folder);
                continue 'files;
            }
            let what = copying(source, &file.destination);
            let message = failure(io::Error::new(error.kind(), error.to_string()), what);
            let stuck = Stuck {
                step: FailedStep::Removal,
                source,
                destination: &file.destination,
                reading: true,
                size: 0,
            };
            // The user may do as they wish with the copy meanwhile.
            if !run.again(&failures, &mut devices, stuck, error, message)? {
                continue 'files;
            }
            held = Received::still_there(run, &file.destination, &hash);
            run.verified_again(verified);
            run.checkpoint().map_err(|error| error.to_string())?;
        }
        run.file_done(source);
    }
    if is_move {
        // Even empty, the sources of the folders left out stay.
        emptied.extend(plan.folders.into_iter().map(|(path, _)| path));
        run.remove_emptied(&mut devices, &emptied)
            .map_err(|error| failure(error, || "Cannot remove the moved folders".into()))?;
    }
    Ok(())
}

/// A file received and verified, held until its source is removed: on Windows, no program can
/// write, move or remove it meanwhile.
struct Received {
    hash: String,
    path: PathBuf,
    copy: File,
    _parents: HeldParents,
}

impl Received {
    /// Holds the copy at `destination` again, if its content still has this `hash`.
    fn still_there(run: &Run, destination: &Path, hash: &str) -> Option<Self> {
        let open = || {
            let parents = HeldParents::new(destination)?;
            let path = parents.resolved_path(destination)?;
            let copy =
                with_sharing_retries(|| platform().open_copied_output(parents.directory(), &path))?;
            let read = crate::systems::copy_hash::hash(&copy, &mut || run.checkpoint())?;
            Ok::<_, io::Error>((read.0 == hash).then_some(Self {
                hash: read.0,
                path,
                copy,
                _parents: parents,
            }))
        };
        open().unwrap_or_else(|error| {
            log::warn!("{destination:?} could not be read again: {error}");
            None
        })
    }

    /// Refused unless its name still leads to it, which is what the user would find.
    fn at_its_destination(&self) -> io::Result<()> {
        // A kind of its own would speak of the source.
        match platform().leads_to(&self.path, &self.copy) {
            Ok(true) => Ok(()),
            Ok(false) => Err(io::Error::other(MOVED_COPY_GONE)),
            Err(error) => Err(io::Error::other(error)),
        }
    }
}

/// Why a file was not received.
struct Refused {
    error: io::Error,
    /// The device did not give it. Otherwise the destination is at fault.
    by_device: bool,
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self {
            error,
            by_device: false,
        }
    }
}

/// Copies `file`, compared with what the device gave.
fn receive(
    run: &Run,
    devices: &mut Devices,
    tree: &DestinationTree,
    file: &Incoming,
    is_move: bool,
) -> Result<Received, Refused> {
    let parents = tree.file_parents(
        &file.destination,
        &mut || run.checkpoint(),
        &mut |created| {
            FileOperationManager::record_created_copy_directory(&run.op, tree, created, is_move)
        },
    )?;
    let destination = parents.resolved_path(&file.destination)?;
    let replaceable =
        || crate::systems::file_copy::check_replacement(parents.directory(), &destination);
    if file.replace {
        replaceable()?;
    }
    let output = Output::new(&parents, &destination, file.replace)?;
    let mut writer = platform().create_operation_output(parents.directory(), output.path())?;
    output.capture(&writer)?;
    let refused = |error| Refused {
        error,
        by_device: true,
    };
    let device = devices.holding(&file.source).map_err(refused)?;
    let mut hasher = blake3::Hasher::new();
    let before = run.op.lock().unwrap().processed_bytes;
    let mut take = |piece: Option<&[u8]>| {
        let Some(bytes) = piece else {
            hasher.reset();
            run.op.lock().unwrap().processed_bytes = before;
            writer.set_len(0)?;
            return writer.rewind();
        };
        writer.write_all(bytes)?;
        hasher.update(bytes);
        run.advance(bytes.len() as u64);
        #[cfg(test)]
        {
            let written = run.op.lock().unwrap().processed_bytes - before;
            space::pretended::written(&destination, written)?;
        }
        Ok(())
    };
    let mut kept = true;
    let read = run.read(device, &file.source, &mut |piece| {
        let taken = take(piece);
        kept = taken.is_ok();
        taken
    });
    read.map_err(|error| Refused {
        error,
        by_device: kept,
    })?;
    let expected = hasher.finalize().to_hex().to_string();
    if file.modified > 0 {
        let date = UNIX_EPOCH + Duration::from_millis(file.modified);
        if let Err(error) = writer.set_times(std::fs::FileTimes::new().set_modified(date)) {
            log::warn!("Date not kept for {}: {error}", destination.display());
        }
    }
    {
        let _writing = run.stages.enter(CopyStage::Writing);
        writer.sync_all()?;
    }
    let verifying = run.stages.enter(CopyStage::Verifying);
    let copied = match output.verified_writer()? {
        Some(copied) => copied,
        None => {
            // It would keep the output from being opened again.
            drop(writer);
            output.open_verified()?
        }
    };
    let (hash, _) = crate::systems::copy_hash::hash(&copied, &mut || run.checkpoint())?;
    if hash != expected {
        return Err(io::Error::other(COPY_DIFFERS_FROM_SOURCE).into());
    }
    drop(verifying);
    if file.replace {
        replaceable()?;
    }
    if is_move {
        output.settle_note()?;
    }
    output.keep(&parents, &copied, file.replace)?;
    if is_move && file.replace {
        // Its new name too, before the source goes: until then only the temporary one leads to
        // the file after a power cut. Not every volume allows it through this handle.
        if let Err(error) = copied.sync_all() {
            log::debug!("Name of {} not flushed: {error}", destination.display());
        }
    }
    record(run, file, &copied, expected.clone());
    Ok(Received {
        hash: expected,
        path: destination,
        copy: copied,
        _parents: parents,
    })
}

/// What undoing the copy needs to find it unchanged.
fn record(run: &Run, file: &Incoming, copied: &File, hash: String) {
    let identity = HistoryFileIdentity::from_file(copied);
    let destination = file.destination.clone();
    let mut journal = run.op.lock().unwrap();
    journal.item_effect(Path::new(&file.source));
    if file.replace {
        journal.overwritten_files.push(destination.clone());
    } else {
        journal.created_files.push(destination.clone());
    }
    journal
        .copied_files
        .push((PathBuf::from(&file.source), destination.clone()));
    journal.copied_file_hashes.push((destination.clone(), hash));
    match identity {
        Ok(identity) => journal.copied_file_identities.push((destination, identity)),
        Err(error) => log::warn!(
            "Copy identity unavailable for {}: {error}",
            destination.display()
        ),
    }
}
