//! From the computer to a folder of a device.
use super::asking::Stuck;
use super::names::{beside, Places};
use super::{above, copying, failure, place, text, Devices, Run};
use crate::models::error::{
    NotEnoughSpace, SourceSelectionFailure, COPY_TARGET_NOT_REPLACEABLE, MOVED_COPY_GONE,
    OVERLAPPING_SOURCES, PORTABLE_HOLDS_NO_LINK,
};
use crate::platform::{NewPortableFile, PortableSession, TrashTransferEntry};
use crate::systems::copied_source::CopiedSource;
use crate::systems::copy_stages::CopyStage;
use crate::systems::file_ops::decisions::{Decisions, Taken};
use crate::systems::file_ops::failures::{Asked, Failures};
use crate::systems::file_ops::questions::FailedStep;
use crate::systems::file_ops::space::{self, Filling};
use crate::systems::kept_handles::HandleRoom;
use crate::systems::source_directories::SourceDirectories;
use crate::systems::source_selection::{
    FoundLink, SelectedEntry, SelectedFile, SelectedLink, SelectionParents, SourceWalk,
};
use crate::utils::portable_path;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

struct Outgoing {
    source: SelectedFile,
    destination: String,
    replace: bool,
}

struct Plan<'a> {
    decisions: &'a Decisions<'a>,
    /// Parents first.
    folders: Vec<(PathBuf, String)>,
    files: Vec<Outgoing>,
    /// The links a move takes nowhere, which leave with their folder.
    quiet: Vec<FoundLink>,
    bytes: u64,
    room: Filling,
    places: Places,
}

/// The size and the date a device is told, read from the file as it is held.
fn announced(file: &File) -> io::Result<(u64, Option<u64>)> {
    let metadata = file.metadata()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_millis() as u64);
    Ok((metadata.len(), modified))
}

impl Plan<'_> {
    /// The names of what `folder` holds, which goes to `destination`, for the free names to
    /// avoid them.
    fn list(&mut self, folder: &Path, destination: &str) {
        let names = folder.read_dir().into_iter().flatten();
        let names = names.map_while(Result::ok).map(|entry| entry.file_name());
        self.places.given.plan_in(Path::new(destination), names);
    }

    /// Adds `selected` and all it holds. Where it goes, and whether something was left out.
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        failures: &Failures,
        selected: SelectedEntry,
        destination: String,
        mut moved: Option<&mut SourceDirectories>,
    ) -> io::Result<(String, bool)> {
        let root = selected.path().to_path_buf();
        // Where it goes, then each folder that takes another name.
        let mut places = HashMap::from([(root.clone(), destination)]);
        let mut skipped = false;
        let mut walk = SourceWalk::new(selected).naming_unread();
        loop {
            let entry = match walk.next(&mut || run.checkpoint()) {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(error) => {
                    let Some((path, listed)) = walk.unread() else {
                        return Err(error);
                    };
                    let mut above = path.ancestors();
                    let (from, to) = above
                        .find_map(|folder| places.get_key_value(folder))
                        .ok_or(io::ErrorKind::InvalidInput)?;
                    let below = path.strip_prefix(from).map_err(io::Error::other)?;
                    let message = format!("Cannot enumerate source {path:?}: {error}");
                    let stuck = Stuck {
                        step: step(moved.is_some()),
                        source: path,
                        destination: &Path::new(to).join(below),
                        reading: true,
                        size: 0,
                    };
                    let kind = error.kind();
                    if run
                        .again(failures, devices, stuck, error, message)
                        .map_err(|message| io::Error::new(kind, message))?
                    {
                        walk.again();
                        continue;
                    }
                    if listed {
                        // Its folder was planned last.
                        self.folders.pop();
                        if let Some(moved) = &mut moved {
                            moved.forget(path);
                        }
                    }
                    run.op.lock().unwrap().total_files += 1;
                    continue;
                }
            };
            run.found();
            let mut above = entry.path().ancestors();
            let (from, to) = above
                .find_map(|folder| places.get_key_value(folder))
                .ok_or(io::ErrorKind::InvalidInput)?;
            // Nothing is taken below a name that was given.
            let fresh = self.places.given.gave(Path::new(to));
            if entry.is_link() && !fresh && self.decisions.skips(entry.path()) {
                skipped = true;
                continue;
            }
            let quiet = |link: &&SelectedLink| link.goes_quietly(&run.op.lock().unwrap().sources);
            if let Some(link) = entry.link().filter(quiet) {
                if moved.is_some() {
                    self.quiet.push(link.clone().found());
                }
                skipped |= entry.path() == root;
                continue;
            }
            if entry.is_link() {
                return Err(io::Error::other(format!(
                    "{PORTABLE_HOLDS_NO_LINK}: {:?}",
                    entry.path()
                )));
            }
            let relative = entry.path().strip_prefix(from).map_err(io::Error::other)?;
            let place = relative.components().fold(to.clone(), |path, name| {
                portable_path::child(&path, &name.as_os_str().to_string_lossy())
            });
            let mut there = 0;
            let taken = if fresh {
                Taken::Free
            } else {
                let existing = devices.entry(&place)?;
                there = existing.as_ref().map_or(0, |existing| existing.size);
                let existing = existing.map(|existing| existing.is_dir);
                self.decisions
                    .taken(entry.path(), entry.is_dir(), existing)?
            };
            match taken {
                Taken::Skip => {
                    skipped = true;
                    if entry.is_dir() {
                        walk.skip_current_dir();
                    }
                    continue;
                }
                Taken::Clash => return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE)),
                _ => {}
            }
            let source = (entry.path(), entry.is_dir());
            let both = taken == Taken::KeepBoth;
            let destination =
                self.places
                    .choose((run, &mut *devices), source, place.clone(), both)?;
            let named = destination != place;
            if named {
                places.insert(entry.path().to_path_buf(), destination.clone());
            }
            if entry.is_dir() {
                if !fresh && !named {
                    self.list(entry.path(), &destination);
                }
                match moved.as_deref_mut() {
                    _ if taken == Taken::Open => skipped = true,
                    Some(moved) => entry.capture_directory(Path::new(&destination), moved)?,
                    None => {}
                }
                self.folders.push((entry.path().to_path_buf(), destination));
            } else {
                let source = entry.into_file()?;
                self.bytes += source.size;
                let replace = taken == Taken::Replace && !named;
                self.room
                    .write(source.size, if replace { there } else { 0 });
                self.files.push(Outgoing {
                    source,
                    destination,
                    replace,
                });
            }
        }
        Ok((places.remove(&root).unwrap_or_default(), skipped))
    }
}

pub(super) fn run(
    run: &Run,
    devices: &mut Devices,
    sources: Vec<PathBuf>,
    target: &Path,
    is_move: bool,
    decisions: &Decisions,
    trash_entries: &[TrashTransferEntry],
) -> Result<(), String> {
    let target = text(target);
    folder(devices, target)?;
    let room = Arc::new(HandleRoom::unbounded());
    let mut parents = SelectionParents::counted_in(room.clone());
    let mut selection = crate::systems::source_path_set::SourcePathSet::default();
    let mut directories = SourceDirectories::counted_in(room);
    let mut plan = Plan {
        decisions,
        folders: Vec::new(),
        files: Vec::new(),
        quiet: Vec::new(),
        bytes: 0,
        room: Filling::default(),
        places: Places::new(run),
    };
    let failures = Failures::new(&run.op, Path::new(target), None, Asked::Room);
    let retried = run.op.lock().unwrap().folders.clone();
    let named = super::conflicts::trashed(trash_entries);
    let mut destinations = Vec::with_capacity(sources.len());
    for source in &sources {
        // An item of the trash takes back the name it had.
        let name = named
            .get(source.as_path())
            .copied()
            .unwrap_or(source)
            .file_name()
            .ok_or("Invalid source name")?
            .to_string_lossy();
        let destination = place(target, retried.get(source), &name);
        plan.places.given.plan(Path::new(&destination));
        destinations.push(destination);
    }
    for (source, destination) in sources.iter().zip(destinations) {
        let selecting = || format!("Cannot select source {source:?}");
        let selected = SelectedEntry::select_in(source, &mut parents)
            .map_err(|error| failure(error, selecting))?;
        if !selection.insert(selected.resolved_path()) {
            return Err(format!("{OVERLAPPING_SOURCES}: {source:?}"));
        }
        for (path, place) in above(source, &destination, retried.get(source), &plan.folders) {
            if is_move {
                SelectedEntry::select_in(&path, &mut parents)
                    .and_then(|entry| entry.capture_directory(Path::new(&place), &mut directories))
                    .map_err(|error| failure(error, selecting))?;
            }
            plan.folders.push((path, place));
        }
        let (planned, is_dir) = (plan.folders.len() + plan.files.len(), selected.is_dir());
        let moved = is_move.then_some(&mut directories);
        let (destination, skipped) = plan
            .add(run, devices, &failures, selected, destination, moved)
            .map_err(|error| failure(error, || format!("Cannot enumerate source {source:?}")))?;
        run.op.lock().unwrap().item_plan(
            source,
            destination.into(),
            plan.folders.len() + plan.files.len() - planned,
            skipped,
            is_move && is_dir,
        );
    }
    // Their handles would keep the emptied folders of a move from being removed.
    drop(parents);
    fits(run, devices, target, &plan.room)?;
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);

    let mut index = 0;
    while let Some((source, folder)) = plan.folders.get(index).cloned() {
        let below = || {
            let files = plan.files.iter().map(|file| &file.source);
            let below = files.filter(|file| file.path().starts_with(&source));
            below.fold((0, 0), |(count, size), file| (count + 1, size + file.size))
        };
        if planned_folder(run, devices, &failures, (&source, &folder), &below, is_move)? {
            index += 1;
            continue;
        }
        // Even empty, the sources of what is left out stay. Another folder of this name is
        // tried in its turn.
        directories.forget(&source);
        let kept = |path: &Path| !path.starts_with(&source);
        plan.folders.retain(|(path, _)| kept(path));
        plan.files.retain(|file| kept(file.source.path()));
    }
    for file in std::mem::take(&mut plan.files) {
        let source = file.source.path().to_path_buf();
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(&source);
        let destination = Path::new(&file.destination);
        let sent = run.delivered(
            devices,
            &failures,
            (&source, destination, file.source.size),
            is_move,
            &mut |devices, tried| {
                if tried && !file.replace && devices.entry(&file.destination)?.is_some() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                send(run, devices.holding(&file.destination)?, &file, is_move)
            },
            &mut |devices, hash| take_away(run, devices, &file, hash),
        )?;
        if sent {
            run.file_done(&source);
        }
    }
    if is_move {
        let _removing = run.stages.enter(CopyStage::RemovingSource);
        directories.leave_with(plan.quiet);
        directories
            .remove_empty(&mut || run.checkpoint(), &mut |directory, _| {
                run.op.lock().unwrap().item_directory_removed(directory)
            })
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn step(is_move: bool) -> FailedStep {
    if is_move {
        FailedStep::Move
    } else {
        FailedStep::Copy
    }
}

/// Creates a planned folder, as `make_folder`. False when it is left out, with the files that
/// come from it, which `below` counts with their size.
pub(super) fn planned_folder(
    run: &Run,
    devices: &mut Devices,
    failures: &Failures,
    (source, folder): (&Path, &str),
    below: &dyn Fn() -> (usize, u64),
    is_move: bool,
) -> Result<bool, String> {
    while let Err(error) = make_folder(run, devices, source, folder)? {
        let what = || format!("Cannot create directory {folder:?}");
        let message = failure(io::Error::new(error.kind(), error.to_string()), what);
        let (files, size) = below();
        let stuck = Stuck {
            step: step(is_move),
            source,
            destination: Path::new(folder),
            reading: false,
            size,
        };
        if !run.again(failures, devices, stuck, error, message.clone())? {
            // It counts for one, with all it was to hold and what could not be read there.
            let mut operation = run.op.lock().unwrap();
            let gone = files + operation.left_out_with(source, &message);
            operation.total_files = (operation.total_files + 1).saturating_sub(gone);
            return Ok(false);
        }
    }
    Ok(true)
}

type Deliver<'a> = &'a mut dyn FnMut(&mut Devices, bool) -> io::Result<String>;
type TakeAway<'a> = &'a mut dyn FnMut(&mut Devices, &str) -> io::Result<()>;

impl Run {
    /// Has a file delivered to `destination`, then its source taken away when it is moved, and
    /// asks about each that fails. Only the second step is done again once the first succeeded,
    /// with a copy that still reads the same. False when it is left out.
    pub(super) fn delivered(
        &self,
        devices: &mut Devices,
        failures: &Failures,
        (source, destination, size): (&Path, &Path, u64),
        is_move: bool,
        deliver: Deliver<'_>,
        take_away: TakeAway<'_>,
    ) -> Result<bool, String> {
        let before = self.op.lock().unwrap().processed_bytes;
        let message = |error: &io::Error| {
            let error = io::Error::new(error.kind(), error.to_string());
            failure(error, copying(source, destination))
        };
        let verified = self.stages.verified();
        let mut tried = false;
        let hash = loop {
            let error = match deliver(devices, tried) {
                Ok(hash) => break hash,
                Err(error) => error,
            };
            self.op.lock().unwrap().processed_bytes = before;
            self.verified_again(verified);
            let (stuck, message) = (
                Stuck {
                    step: step(is_move),
                    source,
                    destination,
                    reading: false,
                    size,
                },
                message(&error),
            );
            if !self.again(failures, devices, stuck, error, message)? {
                return Ok(false);
            }
            tried = true;
        };
        if !is_move {
            return Ok(true);
        }
        self.op.lock().unwrap().item_effect(source);
        let verified = self.stages.verified();
        let mut again = false;
        let copy_gone = || {
            let mut operation = self.op.lock().unwrap();
            operation.copy_gone(source, destination, failures.folder_of(destination));
        };
        while let Err(error) = take_away(devices, &hash) {
            if error.to_string() == MOVED_COPY_GONE {
                copy_gone();
                return Ok(false);
            }
            if std::mem::replace(&mut again, true) && error.kind() == io::ErrorKind::NotFound {
                // Removed, although the device had not said so.
                break;
            }
            let (stuck, message) = (
                Stuck {
                    step: FailedStep::Removal,
                    source,
                    destination,
                    reading: true,
                    size: 0,
                },
                message(&error),
            );
            if !self.again(failures, devices, stuck, error, message)? {
                return Ok(false);
            }
            let kept = devices.holding(text(destination)).and_then(|device| {
                self.read_back(device, text(destination), &hash, CopyStage::Verifying)
            });
            self.verified_again(verified);
            self.checkpoint().map_err(|error| error.to_string())?;
            if let Err(error) = kept {
                // Changed while the user was asked: the source is the only copy left.
                log::warn!("{destination:?} no longer reads as its source: {error}");
                copy_gone();
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Refuses a destination that is not there, before anything is read.
pub(super) fn folder(devices: &mut Devices, target: &str) -> Result<(), String> {
    let found = devices.entry(target).and_then(|entry| match entry {
        Some(entry) if entry.is_dir => Ok(()),
        Some(_) => Err(io::ErrorKind::NotADirectory.into()),
        None => Err(io::ErrorKind::NotFound.into()),
    });
    found.map_err(|error| failure(error, || format!("Cannot hold destination {target:?}")))
}

/// Waits until the device has the room the transfer needs, which it may only say at the end of
/// a long file. An error when nobody makes it.
pub(super) fn fits(
    run: &Run,
    devices: &mut Devices,
    target: &str,
    room: &Filling,
) -> Result<(), String> {
    loop {
        let known = run.op.lock().unwrap().questions.room_made();
        let free = devices
            .holding(target)
            .and_then(|device| device.free_bytes(target));
        let missing = match free {
            Ok(Some(free)) if free < room.most() => {
                NotEnoughSpace::new(Path::new(target), room.most(), free)
            }
            Ok(_) => return Ok(()),
            Err(error) => {
                log::debug!("Free space unknown on the device: {error}");
                return Ok(());
            }
        };
        let waiting = space::Waiting::full(known);
        space::ask(&run.op, missing, None, Path::new(target), waiting, &|| {
            false
        })?;
    }
}

/// Creates a planned folder, unless it is one the transfer merges into.
fn make_folder(
    run: &Run,
    devices: &mut Devices,
    source: &Path,
    path: &str,
) -> Result<io::Result<()>, String> {
    run.checkpoint().map_err(|error| error.to_string())?;
    let destination = Path::new(path);
    run.op.lock().unwrap().item_directory(source, false);
    let mut make = || {
        if devices.entry(path)?.is_some_and(|entry| entry.is_dir) {
            return Ok(false);
        }
        let (parent, name) = portable_path::split(path).ok_or(io::ErrorKind::InvalidInput)?;
        devices.holding(path)?.create_folder(&parent, &name)?;
        Ok(true)
    };
    let created = match make() {
        Ok(created) => created,
        Err(error) => return Ok(Err(error)),
    };
    let mut journal = run.op.lock().unwrap();
    if created {
        journal.item_directory_created(destination);
    }
    journal.item_directory(source, true);
    Ok(Ok(()))
}

fn send(
    run: &Run,
    device: &mut dyn PortableSession,
    file: &Outgoing,
    is_move: bool,
) -> io::Result<String> {
    if !is_move {
        let (_parents, source) = file.source.open_copy()?;
        return deliver(run, device, &source, &file.destination, file.replace);
    }
    // One that could not be removed is refused before it is sent.
    let held = CopiedSource::open_selected(&file.source)?;
    deliver(run, device, held.file(), &file.destination, file.replace)
}

/// Removes the source of `file`, sent, which must still read as `hash`, like its copy.
fn take_away(run: &Run, devices: &mut Devices, file: &Outgoing, hash: &str) -> io::Result<()> {
    let mut held = CopiedSource::open_selected(&file.source)?;
    run.proved(devices, Some((&file.destination, hash)), &mut |_| {
        let waits = run.waits.get();
        held.verify(hash, &mut || run.checkpoint())?;
        Ok(waits)
    })?;
    held.remove_verified(&mut || Ok(()))
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => SourceSelectionFailure::changed(file.source.path()),
            _ => error,
        })
}

/// Sends `source` to `destination`, then reads it back from the device. A file it replaces
/// stays until then. Returns the hash of what was sent.
pub(super) fn deliver(
    run: &Run,
    device: &mut dyn PortableSession,
    source: &File,
    destination: &str,
    replace: bool,
) -> io::Result<String> {
    let (folder, name) = portable_path::split(destination).ok_or(io::ErrorKind::InvalidInput)?;
    let written = if replace { beside(&name) } else { name.clone() };
    let (size, modified) = announced(source)?;
    let mut hasher = blake3::Hasher::new();
    let mut reader = source;
    device.write(
        &NewPortableFile {
            folder: &folder,
            name: &written,
            size,
            modified,
        },
        &mut |buffer| {
            run.checkpoint()?;
            let length = reader.read(buffer)?;
            hasher.update(&buffer[..length]);
            run.advance(length as u64);
            Ok(length)
        },
    )?;
    let hash = hasher.finalize().to_hex().to_string();
    let path = portable_path::child(&folder, &written);
    let kept = run
        .read_back(device, &path, &hash, CopyStage::Verifying)
        .and_then(|_| {
            if replace {
                take_place(device, &path, destination, &name)
            } else {
                Ok(())
            }
        });
    if let Err(error) = kept {
        if let Err(left) = device.remove(&path) {
            log::warn!("Unfinished copy left on the device: {left}");
        }
        return Err(error);
    }
    Ok(hash)
}

/// Gives `path` the name of the file it replaces, which goes last: no step loses both.
fn take_place(
    device: &mut dyn PortableSession,
    path: &str,
    destination: &str,
    name: &str,
) -> io::Result<()> {
    match device.entry(destination) {
        Ok(existing) if existing.is_dir => {
            return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE))
        }
        Ok(_) => {}
        // Removed since the conflict was answered.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return device.rename(path, name),
        Err(error) => return Err(error),
    }
    let aside = beside(name);
    device.rename(destination, &aside)?;
    let (folder, _) = portable_path::split(destination).ok_or(io::ErrorKind::InvalidInput)?;
    let aside = portable_path::child(&folder, &aside);
    if let Err(error) = device.rename(path, name) {
        if let Err(lost) = device.rename(&aside, name) {
            log::warn!("Replaced file left at {aside}: {lost}");
        }
        return Err(error);
    }
    if let Err(error) = device.remove(&aside) {
        log::warn!("Replaced file left at {aside}: {error}");
    }
    Ok(())
}
