//! From a device to itself, or to another one. A move is one request where the device
//! accepts it; everything else goes through a temporary file of the computer, as a device
//! does not read and write at once.
use super::asking::Stuck;
use super::names::Places;
use super::send::{deliver, fits, folder, planned_folder};
use super::{above, failure, place, same_device, text, Devices, Run};
use crate::models::error::{
    COPY_TARGET_NOT_REPLACEABLE, DESTINATION_INSIDE_SOURCE, OVERLAPPING_SOURCES,
};
use crate::models::FileEntry;
use crate::platform::PortableSession;
use crate::systems::file_ops::decisions::{Decisions, Taken};
use crate::systems::file_ops::failures::{Asked, Failures};
use crate::systems::file_ops::questions::FailedStep;
use crate::systems::file_ops::space::Filling;
use crate::systems::given_names::Reason;
use crate::systems::source_path_set::SourcePathSet;
use crate::utils::portable_path;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

struct Transferred {
    source: String,
    destination: String,
    size: u64,
    modified: u64,
    replace: bool,
}

struct Plan<'a> {
    decisions: &'a Decisions<'a>,
    /// Those to make, parents first.
    folders: Vec<(PathBuf, String)>,
    /// Those a move empties, parents first.
    emptied: Vec<String>,
    files: Vec<Transferred>,
    bytes: u64,
    room: Filling,
    places: Places,
}

impl Plan<'_> {
    /// What becomes of `entry`, whose name leads to `destination`, and the size of what is
    /// already there.
    fn taken(
        &self,
        devices: &mut Devices,
        entry: &FileEntry,
        destination: &str,
    ) -> io::Result<(Taken, u64)> {
        let existing = devices.entry(destination)?;
        let there = existing.as_ref().map_or(0, |existing| existing.size);
        let existing = existing.map(|existing| existing.is_dir);
        let source = Path::new(&entry.path);
        let taken = self.decisions.taken(source, entry.is_dir, existing)?;
        Ok((taken, there))
    }

    /// Adds `source` and all it holds. Where it goes, and whether something was left out.
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        source: FileEntry,
        mut root: String,
        is_move: bool,
    ) -> io::Result<(String, bool)> {
        let mut skipped = false;
        let mut selected = true;
        // Nothing is taken below a name that was given.
        let fresh = self.places.given.gave(Path::new(&root));
        let mut pending = vec![(source, root.clone(), fresh)];
        while let Some((entry, place, mut fresh)) = pending.pop() {
            run.checkpoint()?;
            run.found();
            let (taken, there) = match fresh {
                true => (Taken::Free, 0),
                false => self.taken(devices, &entry, &place)?,
            };
            match taken {
                Taken::Skip => {
                    skipped = true;
                    continue;
                }
                Taken::Clash => return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE)),
                _ => {}
            }
            let source = (Path::new(&entry.path), entry.is_dir);
            let both = taken == Taken::KeepBoth;
            let destination =
                self.places
                    .choose((run, &mut *devices), source, place.clone(), both)?;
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
                    let destination = portable_path::child(&destination, &child.name);
                    self.places.given.plan(Path::new(&destination));
                    (child, destination, fresh)
                }));
                let source = PathBuf::from(&entry.path);
                self.folders.push((source, destination));
                if taken == Taken::Open {
                    skipped = true;
                } else {
                    self.emptied.push(entry.path);
                }
            } else {
                self.bytes += entry.size;
                let replace = taken == Taken::Replace && !named;
                // Its source leaves the device before the next file comes.
                let left = is_move && same_device(&entry.path, &destination);
                let freed = [(replace, there), (left, entry.size)];
                let freed = freed.iter().filter(|(freed, _)| *freed);
                self.room
                    .write(entry.size, freed.map(|(_, size)| size).sum());
                self.files.push(Transferred {
                    source: entry.path,
                    destination,
                    size: entry.size,
                    modified: entry.modified,
                    replace,
                });
            }
        }
        Ok((root, skipped))
    }

    /// Adds a selected item, and tells the operation what it amounts to.
    fn select(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        source: FileEntry,
        destination: String,
        is_move: bool,
    ) -> Result<(), String> {
        let planned = self.folders.len() + self.files.len();
        let (path, is_dir) = (PathBuf::from(&source.path), source.is_dir);
        let (destination, skipped) = self
            .add(run, devices, source, destination, is_move)
            .map_err(|error| failure(error, || format!("Cannot read {path:?}")))?;
        run.op.lock().unwrap().item_plan(
            &path,
            destination.into(),
            self.folders.len() + self.files.len() - planned,
            skipped,
            is_move && is_dir,
        );
        Ok(())
    }
}

pub(super) fn run(
    run: &Run,
    devices: &mut Devices,
    sources: Vec<PathBuf>,
    target: &Path,
    is_move: bool,
    decisions: &Decisions,
) -> Result<(), String> {
    let target = text(target);
    folder(devices, target)?;
    let mut plan = Plan {
        decisions,
        folders: Vec::new(),
        emptied: Vec::new(),
        files: Vec::new(),
        bytes: 0,
        room: Filling::default(),
        places: Places::new(run),
    };
    let retried = run.op.lock().unwrap().folders.clone();
    // How many sources have each name.
    let mut names = HashMap::new();
    for source in &sources {
        if let Some((_, name)) = portable_path::split(text(source)) {
            let destination = place(target, retried.get(source), &name);
            plan.places.given.plan(Path::new(&destination));
            *names.entry(destination.to_lowercase()).or_insert(0) += 1;
        }
    }
    let mut whole = Vec::new();
    let mut selection = SourcePathSet::default();
    for source in &sources {
        run.checkpoint().map_err(|error| error.to_string())?;
        let path = text(source);
        let reading = |error| failure(error, || format!("Cannot read {source:?}"));
        if portable_path::is_within(target, path) {
            return Err(format!(
                "Destination {target:?} {DESTINATION_INSIDE_SOURCE} {source:?}"
            ));
        }
        // As `portable_path::is_within` compares them, whatever their case.
        let compared = portable_path::normalized(path).ok_or("Invalid source name")?;
        if !selection.insert(compared.to_lowercase().into()) {
            return Err(format!("{OVERLAPPING_SOURCES}: {source:?}"));
        }
        let entry = devices
            .holding(path)
            .and_then(|device| device.entry(path))
            .map_err(reading)?;
        let mut destination = place(target, retried.get(source), &entry.name);
        let above = above(source, &destination, retried.get(source), &plan.folders);
        if is_move {
            let emptied = above.iter().map(|(path, _)| text(path).to_owned());
            plan.emptied.extend(emptied);
        }
        plan.folders.extend(above);
        // A folder it lacks is made first.
        let there = match (retried.get(source), portable_path::split(&destination)) {
            (Some(_), Some((folder, _))) => devices.entry(&folder).map_err(reading)?.is_some(),
            _ => true,
        };
        if portable_path::same_path(path, &destination) {
            if is_move {
                run.op.lock().unwrap().item_skipped(source);
                continue;
            }
            let given = &plan.places.given;
            destination = devices
                .give(given, &destination, entry.is_dir, Reason::BesideSource)
                .map_err(reading)?;
        } else if is_move && there && same_device(path, target) {
            let (taken, _) = plan.taken(devices, &entry, &destination).map_err(reading)?;
            // Folders of one name merge.
            let merges = entry.is_dir && names.get(&destination.to_lowercase()) > Some(&1);
            let free = taken == Taken::Free && !merges && decisions.whole(source);
            if free || taken == Taken::KeepBoth {
                let item = (source.as_path(), entry.is_dir);
                destination = plan
                    .places
                    .choose((run, &mut *devices), item, destination, !free)
                    .map_err(reading)?;
                run.op.lock().unwrap().item_plan(
                    source,
                    destination.clone().into(),
                    1,
                    false,
                    false,
                );
                whole.push((entry, destination));
                continue;
            }
        }
        plan.select(run, devices, entry, destination, is_move)?;
    }
    run.planned(whole.len(), 0, 0);
    let failures = Failures::new(&run.op, Path::new(target), None, Asked::Room);
    'whole: for (entry, destination) in whole {
        let source = PathBuf::from(&entry.path);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(&source);
        let mut tried = false;
        loop {
            // The device may have moved it, and failed to say so.
            let there =
                |devices: &mut Devices, path: &str| devices.entry(path).map(|it| it.is_some());
            let done = tried
                && matches!(there(devices, &entry.path), Ok(false))
                && matches!(there(devices, &destination), Ok(true));
            let moved = devices.holding(target).and_then(|device| {
                if done {
                    return Ok(());
                }
                relocate(device, &entry.path, &destination)
            });
            let error = match moved {
                Ok(()) => {
                    run.file_done(&source);
                    continue 'whole;
                }
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                    run.op.lock().unwrap().total_files -= 1;
                    plan.places.leave(&destination);
                    plan.select(run, devices, entry, destination, is_move)?;
                    continue 'whole;
                }
                Err(error) => error,
            };
            let what = || format!("Cannot move {source:?} to {destination:?}");
            let message = failure(io::Error::new(error.kind(), error.to_string()), what);
            let stuck = Stuck {
                step: FailedStep::Move,
                source: &source,
                destination: Path::new(&destination),
                reading: false,
                size: 0,
            };
            if !run.again(&failures, devices, stuck, error, message)? {
                continue 'whole;
            }
            tried = true;
        }
    }
    fits(run, devices, target, &plan.room)?;
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);

    let mut index = 0;
    while let Some((source, folder)) = plan.folders.get(index).cloned() {
        let left = |path: &str| portable_path::is_within(path, text(&source));
        let below = || {
            let below = plan.files.iter().filter(|file| left(&file.source));
            below.fold((0, 0), |(count, size), file| (count + 1, size + file.size))
        };
        if planned_folder(run, devices, &failures, (&source, &folder), &below, is_move)? {
            index += 1;
            continue;
        }
        // Even empty, the sources of what is left out stay. Another folder of this name is
        // tried in its turn.
        plan.emptied.retain(|path| !left(path));
        plan.folders.retain(|(path, _)| !left(text(path)));
        plan.files.retain(|file| !left(&file.source));
    }
    for file in &plan.files {
        let source = Path::new(&file.source);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(source);
        let sent = run.delivered(
            devices,
            &failures,
            (source, Path::new(&file.destination), file.size),
            is_move,
            &mut |devices, tried| {
                if tried && !file.replace && devices.entry(&file.destination)?.is_some() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                transfer(run, devices, file)
            },
            &mut |devices, hash| {
                let copy = Some(file.destination.as_str());
                run.remove_moved(devices, &file.source, hash, copy, &|| Ok(()))
            },
        )?;
        if sent {
            run.file_done(source);
        }
    }
    if is_move {
        run.remove_emptied(devices, &plan.emptied)
            .map_err(|error| failure(error, || "Cannot remove the moved folders".into()))?;
    }
    Ok(())
}

/// Moves `path` to `destination`, whose name a device only gives in place.
fn relocate(device: &mut dyn PortableSession, path: &str, destination: &str) -> io::Result<()> {
    let split = |path| portable_path::split(path).ok_or(io::ErrorKind::InvalidInput);
    let ((above, former), (folder, name)) = (split(path)?, split(destination)?);
    let moved = |device: &mut dyn PortableSession, path: &str| {
        device.relocate(path, &folder)?;
        // Asked again: some devices accept the request and move nothing.
        device.entry(destination).map(|_| ())
    };
    if portable_path::same(&former, &name) {
        return moved(device, path);
    }
    device
        .rename(path, &name)
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotConnected => error,
            // It is copied under its new name instead.
            _ => io::ErrorKind::Unsupported.into(),
        })?;
    let renamed = portable_path::child(&above, &name);
    moved(device, &renamed).inspect_err(|_| {
        if let Err(error) = device.rename(&renamed, &former) {
            log::warn!("{renamed:?} keeps this name in its folder: {error}");
        }
    })
}

fn transfer(run: &Run, devices: &mut Devices, file: &Transferred) -> io::Result<String> {
    let mut spool = spool()?;
    let device = devices.holding(&file.source)?;
    run.read(device, &file.source, &mut |piece| match piece {
        Some(bytes) => spool.write_all(bytes),
        None => spool.set_len(0).and_then(|()| spool.rewind()),
    })?;
    if file.modified > 0 {
        let date = UNIX_EPOCH + Duration::from_millis(file.modified);
        spool.set_times(std::fs::FileTimes::new().set_modified(date))?;
    }
    spool.seek(SeekFrom::Start(0))?;
    let device = devices.holding(&file.destination)?;
    deliver(run, device, &spool, &file.destination, file.replace)
}

/// A file no name leads to once closed, even by a crash.
fn spool() -> io::Result<File> {
    let name = format!("oxyde-portable-{}", uuid::Uuid::new_v4().simple());
    let path = crate::app_paths::temporary_dir()?.join(name);
    let mut options = File::options();
    options.read(true).write(true).create_new(true);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    let file = options.open(&path)?;
    #[cfg(not(target_os = "windows"))]
    std::fs::remove_file(&path)?;
    Ok(file)
}
