//! From a device to a folder of the computer.
use super::names::{local, Taken};
use super::{copying, decision, failure, text, Devices, Resolutions, Run};
use crate::models::error::{
    COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE, PORTABLE_DEVICE_GONE,
};
use crate::models::transaction::HistoryFileIdentity;
use crate::models::FileEntry;
use crate::platform::platform;
use crate::systems::copy_output::Output;
use crate::systems::copy_stages::CopyStage;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_ops::left_out::{self, After};
use crate::systems::file_ops::retry::moved_folders;
use crate::systems::file_ops::{device_conversion, FileOperationManager};
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// A file to receive.
struct Incoming {
    source: String,
    destination: PathBuf,
    size: u64,
    modified: u64,
    replace: bool,
}

#[derive(Default)]
struct Plan {
    /// Parents first, with where each goes.
    folders: Vec<(String, PathBuf)>,
    files: Vec<Incoming>,
    bytes: u64,
}

impl Plan {
    /// Adds `source` and all it holds. Whether something was left out.
    fn add(
        &mut self,
        run: &Run,
        devices: &mut Devices,
        source: FileEntry,
        destination: PathBuf,
        resolutions: &Resolutions,
    ) -> io::Result<bool> {
        let mut skipped = false;
        let mut pending = vec![(source, destination)];
        while let Some((entry, destination)) = pending.pop() {
            run.checkpoint()?;
            // A broken link occupies the name too.
            let existing = match destination.symlink_metadata() {
                Ok(_) => Some(destination.is_dir()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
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
            if entry.is_dir {
                let children = devices
                    .holding(&entry.path)?
                    .list(&entry.path, &run.cancel)?;
                pending.extend(children.into_iter().rev().map(|child| {
                    let destination = destination.join(local(&child.name));
                    (child, destination)
                }));
                self.folders.push((entry.path, destination));
            } else {
                self.bytes += entry.size;
                self.files.push(Incoming {
                    source: entry.path,
                    destination,
                    size: entry.size,
                    modified: entry.modified,
                    replace,
                });
            }
        }
        Ok(skipped)
    }

    fn len(&self) -> usize {
        self.folders.len() + self.files.len()
    }
}

pub(super) fn run(
    run: &Run,
    sources: Vec<PathBuf>,
    target: &Path,
    is_move: bool,
    resolutions: &Resolutions,
) -> Result<(), String> {
    let tree = DestinationTree::new(target)
        .map_err(|error| format!("Cannot hold destination {target:?}: {error}"))?;
    let target = tree.path().to_path_buf();
    let mut devices = Devices::default();
    let mut plan = Plan::default();
    let retried = run.op.lock().unwrap().folders.clone();
    // Those a move was emptying before its retry.
    let mut emptied: Vec<String> = Vec::new();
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
        let skipped = plan
            .add(run, &mut devices, entry, destination.clone(), resolutions)
            .map_err(|error| failure(error, reading))?;
        run.op.lock().unwrap().item_plan(
            source,
            destination,
            plan.len() - planned,
            skipped,
            is_move && is_dir,
        );
    }
    let folders: Vec<PathBuf> = plan.folders.iter().map(|(_, path)| path.clone()).collect();
    crate::systems::file_ops::copy::validate_destinations(
        &target,
        folders.iter(),
        plan.files.iter().map(|file| &file.destination),
        false,
        &mut || run.checkpoint(),
    )
    .map_err(|error| error.to_string())?;
    let verified = plan.bytes * if is_move { 2 } else { 1 };
    run.planned(plan.files.len(), plan.bytes, verified);

    for (_, folder) in &plan.folders {
        run.op.lock().unwrap().item_directory(folder, false);
        tree.ensure_directory(folder, &mut || run.checkpoint(), &mut |created| {
            FileOperationManager::record_created_copy_directory(&run.op, &tree, created, is_move)
        })
        .map_err(|error| failure(error, || format!("Cannot create directory {folder:?}")))?;
        run.op.lock().unwrap().item_directory(folder, true);
    }
    let gone = || {
        let files = plan
            .files
            .iter()
            .map(|file| (Path::new(&file.source), file.destination.as_path()));
        run.op.lock().unwrap().device_left(files, &target);
        PORTABLE_DEVICE_GONE.to_string()
    };
    for file in &plan.files {
        let source = Path::new(&file.source);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(source);
        let before = run.op.lock().unwrap().processed_bytes;
        let copied = receive(run, &mut devices, &tree, file, is_move);
        let hash = match copied {
            Ok(hash) => hash,
            Err(error) => {
                let what = copying(source, &file.destination);
                let what = device_conversion::explain(what(), &error, source);
                let after = left_out::after(&error, || devices.entry(&file.source).is_ok());
                let message = failure(error, || what);
                match after {
                    After::Others => {}
                    After::Gone => return Err(gone()),
                    After::Stop => return Err(message),
                }
                let mut operation = run.op.lock().unwrap();
                operation.processed_bytes = before;
                let folder = left_out::folder_in(&target, &file.destination);
                operation.leave_out(source, folder, file.size, message);
                continue;
            }
        };
        if is_move {
            devices
                .holding(&file.source)
                .and_then(|device| run.remove_moved(device, &file.source, &hash))
                .map_err(|error| match error.kind() {
                    io::ErrorKind::NotConnected => gone(),
                    _ => failure(error, copying(source, &file.destination)),
                })?;
        }
        run.file_done(source);
    }
    if is_move {
        emptied.extend(plan.folders.into_iter().map(|(path, _)| path));
        run.remove_emptied(&mut devices, &emptied)
            .map_err(|error| failure(error, || "Cannot remove the moved folders".into()))?;
    }
    Ok(())
}

/// Copies `file`, compared with what the device gave. Returns the hash of its content.
fn receive(
    run: &Run,
    devices: &mut Devices,
    tree: &DestinationTree,
    file: &Incoming,
    is_move: bool,
) -> io::Result<String> {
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
    let device = devices.holding(&file.source)?;
    let mut hasher = blake3::Hasher::new();
    let before = run.op.lock().unwrap().processed_bytes;
    run.read(device, &file.source, &mut |piece| {
        let Some(bytes) = piece else {
            hasher.reset();
            run.op.lock().unwrap().processed_bytes = before;
            writer.set_len(0)?;
            return writer.rewind();
        };
        writer.write_all(bytes)?;
        hasher.update(bytes);
        run.advance(bytes.len() as u64);
        Ok(())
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
        return Err(io::Error::other(COPY_DIFFERS_FROM_SOURCE));
    }
    drop(verifying);
    if file.replace {
        replaceable()?;
    }
    output.keep(&parents, &copied, file.replace)?;
    record(run, file, &copied, expected.clone());
    Ok(expected)
}

/// What undoing the copy needs to find it unchanged.
fn record(run: &Run, file: &Incoming, copied: &std::fs::File, hash: String) {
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
