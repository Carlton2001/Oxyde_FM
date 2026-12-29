//! From a device to a folder of the computer.
use super::names::local;
use super::{copying, failure, text, Devices, Run};
use crate::models::error::{
    COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE, PORTABLE_DEVICE_GONE,
};
use crate::models::transaction::HistoryFileIdentity;
use crate::models::FileEntry;
use crate::platform::platform;
use crate::systems::copy_output::Output;
use crate::systems::copy_stages::CopyStage;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_ops::copy::Destinations;
use crate::systems::file_ops::decisions::{Decisions, Taken};
use crate::systems::file_ops::left_out::{self, After};
use crate::systems::file_ops::retry::moved_folders;
use crate::systems::file_ops::space;
use crate::systems::file_ops::{device_conversion, FileOperationManager};
use crate::systems::given_names::{follow, on_disk, GivenNames, Reason};
use crate::utils::portable_path;
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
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
    let tree = DestinationTree::new(target)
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
    for index in 0..plan.folders.len() {
        let (source, mut folder) = plan.folders[index].clone();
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
            let Some(next) = another(&source, &folder, &error) else {
                let what = || format!("Cannot create directory {folder:?}");
                return Err(failure(error, what));
            };
            plan.renamed(&folder, &next);
            folder = next;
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
    let largest = platform().largest_file(tree.directory());
    for file in &plan.files {
        let source = Path::new(&file.source);
        run.checkpoint().map_err(|error| error.to_string())?;
        run.started(source);
        let before = run.op.lock().unwrap().processed_bytes;
        let mut file = file.clone();
        let copied = loop {
            let known = run.op.lock().unwrap().questions.room_made();
            let copied = receive(run, &mut devices, &tree, &file, is_move);
            let refused = copied.as_ref().err();
            // One its volume cannot hold is answered as a full disk too.
            let holds = |size| largest.is_none_or(|largest| size <= largest);
            if refused.is_some_and(|error| space::full(error) && holds(file.size)) {
                run.op.lock().unwrap().processed_bytes = before;
                let folder = file.destination.parent().unwrap_or(&target);
                space::refill(&run.op, folder, (source, file.size), known, &|| false)?;
                continue;
            }
            match refused.and_then(|error| another(&file.source, &file.destination, error)) {
                Some(next) => file.destination = next,
                None => break copied,
            }
        };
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
