//! From a device to itself, or to another one. A move is one request where the device
//! accepts it; everything else goes through a temporary file of the computer, as a device
//! does not read and write at once.
use super::names::Taken;
use super::send::{deliver, fits, folder, make_folder};
use super::{copying, decision, failure, same_device, text, Devices, Resolutions, Run};
use crate::models::error::{
    TransferDestinationCollision, COPY_TARGET_NOT_REPLACEABLE, DESTINATION_INSIDE_SOURCE,
    OVERLAPPING_SOURCES,
};
use crate::models::FileEntry;
use crate::systems::transfer_naming::CopyNames;
use crate::utils::portable_path;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

struct Transferred {
    source: String,
    destination: String,
    modified: u64,
    replace: bool,
}

#[derive(Default)]
struct Plan {
    folders: Vec<(String, String)>,
    files: Vec<Transferred>,
    bytes: u64,
    names: HashSet<String>,
}

impl Plan {
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        source: FileEntry,
        destination: String,
        resolutions: &Resolutions,
    ) -> io::Result<bool> {
        let mut skipped = false;
        let mut pending = vec![(source, destination)];
        while let Some((entry, destination)) = pending.pop() {
            run.checkpoint()?;
            let existing = devices.entry(&destination)?.map(|existing| existing.is_dir);
            let decided = decision(resolutions, Path::new(&entry.path));
            let replace = match Taken::by(entry.is_dir, existing, decided) {
                Taken::Free | Taken::Merge => false,
                Taken::Replace => true,
                Taken::Skip => {
                    skipped = true;
                    continue;
                }
                Taken::Clash => return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE)),
            };
            let new = self.names.insert(destination.to_lowercase());
            if entry.is_dir {
                let children = devices
                    .holding(&entry.path)?
                    .list(&entry.path, &run.cancel)?;
                pending.extend(children.into_iter().rev().map(|child| {
                    let destination = portable_path::child(&destination, &child.name);
                    (child, destination)
                }));
                self.folders.push((entry.path, destination));
            } else if new {
                self.bytes += entry.size;
                self.files.push(Transferred {
                    source: entry.path,
                    destination,
                    modified: entry.modified,
                    replace,
                });
            } else {
                return Err(io::Error::other(TransferDestinationCollision {
                    path: destination,
                }));
            }
        }
        Ok(skipped)
    }

    /// Adds a selected item, and tells the operation what it amounts to.
    fn select(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        source: FileEntry,
        destination: String,
        resolutions: &Resolutions,
        is_move: bool,
    ) -> Result<(), String> {
        let planned = self.folders.len() + self.files.len();
        let (path, is_dir) = (PathBuf::from(&source.path), source.is_dir);
        let skipped = self
            .add(run, devices, source, destination.clone(), resolutions)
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
    resolutions: &Resolutions,
) -> Result<(), String> {
    let target = text(target);
    folder(devices, target)?;
    let suffix = run.op.lock().unwrap().copy_name_suffix.clone();
    let mut plan = Plan::default();
    let mut whole = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let path = text(source);
        let reading = |error| failure(error, || format!("Cannot read {source:?}"));
        if portable_path::is_within(target, path) {
            return Err(format!(
                "Destination {target:?} {DESTINATION_INSIDE_SOURCE} {source:?}"
            ));
        }
        let overlaps = |other: &PathBuf| {
            let other = text(other);
            portable_path::is_within(path, other) || portable_path::is_within(other, path)
        };
        if sources[..index].iter().any(overlaps) {
            return Err(format!("{OVERLAPPING_SOURCES}: {source:?}"));
        }
        let entry = devices
            .holding(path)
            .and_then(|device| device.entry(path))
            .map_err(reading)?;
        let mut destination = portable_path::child(target, &entry.name);
        if portable_path::same_path(path, &destination) {
            if is_move {
                run.op.lock().unwrap().item_skipped(source);
                continue;
            }
            destination =
                copy_name(devices, target, &entry, &suffix, &plan.names).map_err(reading)?;
        } else if is_move
            && same_device(path, target)
            && devices.entry(&destination).map_err(reading)?.is_none()
            && plan.names.insert(destination.to_lowercase())
        {
            run.op
                .lock()
                .unwrap()
                .item_plan(source, destination.clone().into(), 1, false, false);
            whole.push((entry, destination));
            continue;
        }
        plan.select(run, devices, entry, destination, resolutions, is_move)?;
    }
    run.planned(whole.len(), 0, 0);
    for (entry, destination) in whole {
        let source = PathBuf::from(&entry.path);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(&source);
        let moved = devices.holding(target).and_then(|device| {
            device.relocate(&entry.path, target)?;
            // Asked again: some devices accept the request and move nothing.
            device.entry(&destination).map(|_| ())
        });
        match moved {
            Ok(()) => run.file_done(&source),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                run.op.lock().unwrap().total_files -= 1;
                plan.names.remove(&destination.to_lowercase());
                plan.select(run, devices, entry, destination, resolutions, is_move)?;
            }
            Err(error) => {
                let what = || format!("Cannot move {source:?} to {destination:?}");
                return Err(failure(error, what));
            }
        }
    }
    fits(devices, target, plan.bytes)?;
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);

    for (_, destination) in &plan.folders {
        make_folder(run, devices, destination)?;
    }
    for file in &plan.files {
        let source = Path::new(&file.source);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(source);
        transfer(run, devices, file, is_move)
            .map_err(|error| failure(error, copying(source, Path::new(&file.destination))))?;
        run.file_done(source);
    }
    if is_move {
        let folders: Vec<String> = plan.folders.into_iter().map(|(path, _)| path).collect();
        run.remove_emptied(devices, &folders)
            .map_err(|error| failure(error, || "Cannot remove the moved folders".into()))?;
    }
    Ok(())
}

/// The first free « name - Copy » in `folder`, as beside an item of the computer.
fn copy_name(
    devices: &mut Devices,
    folder: &str,
    source: &FileEntry,
    suffix: &str,
    given: &HashSet<String>,
) -> io::Result<String> {
    for name in CopyNames::new(Path::new(&source.name), source.is_dir, suffix)? {
        let path = portable_path::child(folder, &name.to_string_lossy());
        if !given.contains(&path.to_lowercase()) && devices.entry(&path)?.is_none() {
            return Ok(path);
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn transfer(run: &Run, devices: &mut Devices, file: &Transferred, is_move: bool) -> io::Result<()> {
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
    let hash = deliver(run, device, &spool, &file.destination, file.replace)?;
    let source = Path::new(&file.source);
    run.op.lock().unwrap().item_effect(source);
    if is_move {
        run.remove_moved(devices.holding(&file.source)?, &file.source, &hash)?;
    }
    Ok(())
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
