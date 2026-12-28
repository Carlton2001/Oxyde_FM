//! From the computer to a folder of a device.
use super::names::{beside, Taken};
use super::{copying, decision, failure, text, Devices, Resolutions, Run};
use crate::models::error::{
    SourceSelectionFailure, TransferDestinationCollision, COPY_TARGET_NOT_REPLACEABLE,
    OVERLAPPING_SOURCES, PORTABLE_HOLDS_NO_LINK,
};
use crate::platform::{NewPortableFile, PortableSession, TrashTransferEntry};
use crate::systems::copied_source::CopiedSource;
use crate::systems::copy_stages::CopyStage;
use crate::systems::source_directories::SourceDirectories;
use crate::systems::source_selection::{
    FoundLink, SelectedEntry, SelectedFile, SelectedLink, SelectionParents, SourceWalk,
};
use crate::utils::portable_path;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

struct Outgoing {
    source: SelectedFile,
    destination: String,
    replace: bool,
}

#[derive(Default)]
struct Plan {
    /// Parents first.
    folders: Vec<String>,
    files: Vec<Outgoing>,
    /// The links a move takes nowhere, which leave with their folder.
    quiet: Vec<FoundLink>,
    bytes: u64,
    /// Destinations given so far, whose case a device does not tell apart.
    names: HashSet<String>,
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

impl Plan {
    fn take_name(&mut self, destination: &str) -> io::Result<()> {
        if self.names.insert(destination.to_lowercase()) {
            return Ok(());
        }
        Err(io::Error::other(TransferDestinationCollision {
            path: destination.into(),
        }))
    }

    /// Adds `selected` and all it holds. Whether something was left out.
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        selected: SelectedEntry,
        destination: &str,
        resolutions: &Resolutions,
        mut moved: Option<&mut SourceDirectories>,
    ) -> io::Result<bool> {
        let root = selected.path().to_path_buf();
        let mut skipped = false;
        let mut walk = SourceWalk::new(selected);
        while let Some(entry) = walk.next(&mut || run.checkpoint())? {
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
            let relative = entry.path().strip_prefix(&root).map_err(io::Error::other)?;
            let destination = relative
                .components()
                .fold(destination.to_owned(), |path, name| {
                    portable_path::child(&path, &name.as_os_str().to_string_lossy())
                });
            let existing = devices.entry(&destination)?.map(|existing| existing.is_dir);
            let decided = decision(resolutions, entry.path());
            let replace = match Taken::by(entry.is_dir(), existing, decided) {
                Taken::Free | Taken::Merge => false,
                Taken::Replace => true,
                Taken::Skip => {
                    skipped = true;
                    if entry.is_dir() {
                        walk.skip_current_dir();
                    }
                    continue;
                }
                Taken::Clash => return Err(io::Error::other(COPY_TARGET_NOT_REPLACEABLE)),
            };
            if entry.is_dir() {
                if let Some(moved) = moved.as_deref_mut() {
                    entry.capture_directory(Path::new(&destination), moved)?;
                }
                // Folders of one name selected in several places merge.
                self.names.insert(destination.to_lowercase());
                self.folders.push(destination);
            } else {
                self.take_name(&destination)?;
                let source = entry.into_file()?;
                self.bytes += source.size;
                self.files.push(Outgoing {
                    source,
                    destination,
                    replace,
                });
            }
        }
        Ok(skipped)
    }
}

pub(super) fn run(
    run: &Run,
    devices: &mut Devices,
    sources: Vec<PathBuf>,
    target: &Path,
    is_move: bool,
    resolutions: &Resolutions,
    trash_entries: &[TrashTransferEntry],
) -> Result<(), String> {
    let target = text(target);
    folder(devices, target)?;
    let mut parents = SelectionParents::default();
    let mut selection = crate::systems::source_path_set::SourcePathSet::default();
    let mut directories = SourceDirectories::counted_in(Default::default());
    let mut plan = Plan::default();
    for source in &sources {
        let selecting = || format!("Cannot select source {source:?}");
        let selected = SelectedEntry::select_in(source, &mut parents)
            .map_err(|error| failure(error, selecting))?;
        if !selection.insert(selected.resolved_path()) {
            return Err(format!("{OVERLAPPING_SOURCES}: {source:?}"));
        }
        // An item of the trash takes back the name it had.
        let name = trash_entries
            .iter()
            .find(|entry| entry.path == *source)
            .map_or(source.as_path(), |entry| entry.original_path.as_path())
            .file_name()
            .ok_or("Invalid source name")?
            .to_string_lossy()
            .into_owned();
        let destination = portable_path::child(target, &name);
        let (planned, is_dir) = (plan.folders.len() + plan.files.len(), selected.is_dir());
        let moved = is_move.then_some(&mut directories);
        let skipped = plan
            .add(run, devices, selected, &destination, resolutions, moved)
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
    fits(devices, target, plan.bytes)?;
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);

    for folder in &plan.folders {
        make_folder(run, devices, folder)?;
    }
    for file in std::mem::take(&mut plan.files) {
        let source = file.source.path().to_path_buf();
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(&source);
        let sent = devices
            .holding(&file.destination)
            .and_then(|device| send(run, device, &file, is_move));
        sent.map_err(|error| failure(error, copying(&source, Path::new(&file.destination))))?;
        run.file_done(&source);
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

/// Refuses a destination that is not there, before anything is read.
pub(super) fn folder(devices: &mut Devices, target: &str) -> Result<(), String> {
    let found = devices.entry(target).and_then(|entry| match entry {
        Some(entry) if entry.is_dir => Ok(()),
        Some(_) => Err(io::ErrorKind::NotADirectory.into()),
        None => Err(io::ErrorKind::NotFound.into()),
    });
    found.map_err(|error| failure(error, || format!("Cannot hold destination {target:?}")))
}

/// A device out of room may only say so at the end of a long file.
pub(super) fn fits(devices: &mut Devices, target: &str, bytes: u64) -> Result<(), String> {
    let free = devices
        .holding(target)
        .and_then(|device| device.free_bytes(target));
    match free {
        Ok(Some(free)) if free < bytes => Err("error_disk_full".into()),
        Ok(_) => Ok(()),
        Err(error) => {
            log::debug!("Free space unknown on the device: {error}");
            Ok(())
        }
    }
}

/// Creates a planned folder, unless it is one the transfer merges into.
pub(super) fn make_folder(run: &Run, devices: &mut Devices, path: &str) -> Result<(), String> {
    run.checkpoint().map_err(|error| error.to_string())?;
    let destination = Path::new(path);
    run.op.lock().unwrap().item_directory(destination, false);
    let mut make = || {
        if devices.entry(path)?.is_some_and(|entry| entry.is_dir) {
            return Ok(false);
        }
        let (parent, name) = portable_path::split(path).ok_or(io::ErrorKind::InvalidInput)?;
        devices.holding(path)?.create_folder(&parent, &name)?;
        Ok(true)
    };
    let created =
        make().map_err(|error| failure(error, || format!("Cannot create directory {path:?}")))?;
    let mut journal = run.op.lock().unwrap();
    if created {
        journal.item_directory_created(destination);
    }
    journal.item_directory(destination, true);
    Ok(())
}

fn send(
    run: &Run,
    device: &mut dyn PortableSession,
    file: &Outgoing,
    is_move: bool,
) -> io::Result<()> {
    if !is_move {
        let (_parents, source) = file.source.open_copy()?;
        deliver(run, device, &source, &file.destination, file.replace)?;
        return Ok(());
    }
    let mut held = CopiedSource::open_selected(&file.source)?;
    let hash = deliver(run, device, held.file(), &file.destination, file.replace)?;
    run.op.lock().unwrap().item_effect(file.source.path());
    held.verify(&hash, &mut || run.checkpoint())?;
    held.remove_verified(&mut || run.checkpoint())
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
        .and_then(|()| {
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
