//! Parent-owned files and destinations for the headless archive codecs.
use super::archive_links::{Content, Created, Left, LinkPolicy, Links, ViewUse};
use super::archive_members::{Kept, Records};
use super::archive_owned_tree::OwnedTree;
use super::file_ops::{Announced, FileOperation, FileOperationManager};
use super::output_completion::Completion;
use super::output_durability::Durability;
use crate::{
    platform::platform,
    utils::{
        archive::ArchiveFormat,
        archive_io_protocol::{
            invalid, Control, Entry, Format, Frame, Limits, Message, Operation, MAX_BLOCK,
        },
        archive_io_state::{name_key, ExtractionState},
        archive_limits::{ArchiveBudget, ArchiveLimits},
        archive_security::relative_archive_path,
    },
};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
};

pub(crate) fn controls(op: Option<&Arc<Mutex<FileOperation>>>) -> impl Fn() -> io::Result<Control> {
    let flags = op.map(|op| {
        let op = op.lock().unwrap();
        (
            op.cancel_flag.clone(),
            op.pause_flag.clone(),
            op.turbo_flag.clone(),
        )
    });
    move || {
        Ok(flags
            .as_ref()
            .map_or(Control::default(), |(cancel, pause, turbo)| Control {
                cancelled: cancel.load(Ordering::Relaxed),
                paused: pause.load(Ordering::Relaxed),
                turbo: turbo.load(Ordering::Relaxed),
            }))
    }
}
pub(crate) fn format(path: &Path) -> io::Result<Format> {
    Ok(match ArchiveFormat::from_path(path).ok_or_else(invalid)? {
        ArchiveFormat::Zip => Format::Zip,
        ArchiveFormat::SevenZip => Format::SevenZip,
        ArchiveFormat::Tar => Format::Tar,
        ArchiveFormat::TarGz => Format::TarGz,
        ArchiveFormat::TarXz => Format::TarXz,
        ArchiveFormat::TarBz2 => Format::TarBz2,
        ArchiveFormat::TarZst => Format::TarZst,
        ArchiveFormat::TarLz4 => Format::TarLz4,
        ArchiveFormat::TarLzma => Format::TarLzma,
        ArchiveFormat::Stream(codec) => Format::Stream(codec),
        ArchiveFormat::Iso => Format::Iso,
        ArchiveFormat::Rar => Format::Rar,
    })
}
pub(crate) fn stream_name(path: &Path, format: Format) -> io::Result<Option<String>> {
    match format {
        Format::Stream(_) => crate::utils::archive::stream_member_name(path)
            .map(Some)
            .ok_or_else(invalid),
        _ => Ok(None),
    }
}
pub(crate) fn limits(value: ArchiveLimits) -> Limits {
    Limits {
        entries: value.max_entries as u64,
        bytes: value.max_bytes,
        depth: value.max_depth as u64,
        seconds: value.max_duration.as_secs(),
        decoded: value.decoded(),
    }
}
fn ack() -> Frame {
    Frame::new(Message::Ack {
        pause: false,
        turbo: false,
    })
}
pub(crate) fn watch_io(
    op: Option<&Arc<Mutex<FileOperation>>>,
    remaining: std::time::Duration,
) -> io::Result<crate::platform::IoCancellationGuard> {
    let (cancel, pause) = op
        .map(|op| {
            let locked = op.lock().unwrap();
            (locked.cancel_flag.clone(), locked.pause_flag.clone())
        })
        .unwrap_or_default();
    platform().watch_broker_io(remaining, cancel, pause)
}

/// What an archive held besides files and folders.
#[derive(Debug, Default)]
pub(crate) struct Decoded {
    /// The links and the special files not created.
    pub left: Vec<Left>,
    /// The selected member, when it is one of them: nothing was written then.
    pub selected: Option<Content>,
    /// What a view needs besides its files.
    pub records: Records,
    /// The permissions the archive gives to items decoded aside, where they were not set.
    pub modes: HashMap<PathBuf, u32>,
}

/// One member decoded alone, for an action that no operation follows.
#[derive(Clone, Copy)]
pub(crate) struct Selected<'a> {
    pub member: &'a str,
    /// Where the file is written: the name of the link that led to it.
    pub name: &'a str,
    pub checkpoint: &'a dyn Fn() -> io::Result<()>,
}

/// The permissions an archive gives, under the umask as `tar` applies it, and never the
/// bits that lend the rights of a file's owner.
#[derive(Clone, Copy)]
struct Modes {
    umask: u32,
    /// Whether the archive always gives them: one without any gives none otherwise.
    told: bool,
}
impl Modes {
    /// None where files have no such permissions, and for a view no file leaves.
    fn new(policy: &LinkPolicy, format: Format) -> Option<Self> {
        let umask = platform().umask()?;
        let told = format.is_tar();
        (!matches!(
            policy,
            LinkPolicy::Tell | LinkPolicy::Hold(ViewUse::Rebuilt, _)
        ))
        .then_some(Self { umask, told })
    }
    fn own(entry: &Entry) -> u32 {
        if entry.directory {
            0o700
        } else {
            0o600
        }
    }
    fn given(self, entry: &Entry) -> u32 {
        match entry.mode {
            0 if self.told => 0,
            0 if entry.directory => 0o777,
            0 => 0o666,
            mode => mode,
        }
    }
    /// Set at once, with what is still needed to write the item or to remove it.
    fn first(self, entry: &Entry) -> u32 {
        (self.given(entry) | Self::own(entry)) & 0o777 & !self.umask
    }
    /// What the archive gives, set last when it leaves its owner less.
    fn last(self, entry: &Entry) -> Option<u32> {
        let mode = self.given(entry);
        (mode & Self::own(entry) != Self::own(entry)).then_some(mode & 0o777 & !self.umask)
    }
}
/// A volume without permissions, such as FAT, keeps its own.
fn unless_refused(path: &Path, result: io::Result<()>) {
    if let Err(error) = result {
        log::debug!("Permissions of {} not set: {error}", path.display());
    }
}

/// `durability` says what becomes of the files decoded: only a private view may ask for
/// less than [`Durability::Kept`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn decode(
    path: &Path,
    mut source: File,
    target: &mut OwnedTree,
    alone: Option<Selected<'_>>,
    budget: &ArchiveBudget,
    op: Option<&Arc<Mutex<FileOperation>>>,
    durability: Durability,
    policy: LinkPolicy,
) -> io::Result<Decoded> {
    let (cancel, pause) = op
        .map(|op| {
            let locked = op.lock().unwrap();
            (locked.cancel_flag.clone(), locked.pause_flag.clone())
        })
        .unwrap_or_default();
    let _io_cancellation = platform().watch_broker_io(budget.remaining()?, cancel, pause)?;
    let format = format(path)?;
    let selected = alone.map(|alone| alone.member);
    let flags = controls(op);
    let control = || {
        let mut control = flags()?;
        control.cancelled |= alone.is_some_and(|alone| (alone.checkpoint)().is_err());
        Ok::<_, io::Error>(control)
    };
    let place = |entry: &Entry| {
        relative_archive_path(alone.map_or(entry.name.as_str(), |alone| alone.name))
    };
    let checkpoint = || loop {
        platform().check_broker_pressure()?;
        let current = control()?;
        if current.cancelled {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Operation cancelled",
            ));
        }
        if !current.paused {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let mut fidelity = if format == Format::Tar {
        Some(crate::utils::tar_fidelity::Verifier::new(
            crate::utils::tar_fidelity::scan(&mut source, budget.limits(), selected, true, &|| {
                budget.checkpoint(&checkpoint)
            })
            .map_err(|error| {
                crate::utils::tar_fidelity::source_error(error, |name| policy.repeated(name))
            })?,
        ))
    } else {
        None
    };
    // What it holds is compared with the room before anything is written, as soon as it is
    // listed: a compressed TAR and a RAR only list it as they go.
    let mut announced = Announced::default();
    let room = |announced: &Announced, folder: &Path| match op {
        Some(op) => announced.check(op, folder).map_err(io::Error::other),
        None => Ok(()),
    };
    if let Some(verifier) = &fidelity {
        verifier.sizes().for_each(|size| announced.add(size));
        room(&announced, target.path())?;
    }
    let mut limits = limits(budget.limits());
    limits.seconds = budget.remaining()?.as_secs().saturating_add(1);
    let mut state = ExtractionState::new(
        limits,
        selected,
        selected.is_some()
            || matches!(
                format,
                Format::Zip | Format::SevenZip | Format::Iso | Format::Stream(_)
            ),
    )?;
    // A RAR volume brings its whole set, read as sources 0, 1, 2…
    let mut volumes = super::archive_volumes::VolumeFiles::open(path, source)?;
    let size = volumes.first_size();
    let provenance_parent = super::path_parents::HeldParents::new(path)?;
    let provenance = platform().read_archive_output_provenance(
        provenance_parent.directory(),
        volumes.first(),
        path,
    )?;
    let modes = Modes::new(&policy, format);
    let mut links = Links::new(policy.clone());
    let mut output: Option<File> = None;
    let mut completion = Completion::new(durability, provenance);
    let mut file_finished = || {
        if let Some(op) = op {
            op.lock().unwrap().processed_files += 1;
        }
    };
    let mut decoded = 0u64;
    let decoded_limit = limits
        .decoded
        .checked_add(limits.entries.checked_mul(4096).ok_or_else(invalid)?)
        .and_then(|n| {
            n.checked_mul(
                // Compressed selections and single streams decode twice: size, then content.
                if (selected.is_some() && format.tar_codec().is_some())
                    || matches!(format, Format::Stream(_))
                {
                    2
                } else {
                    1
                },
            )
        })
        .ok_or_else(invalid)?;
    let operation = Operation::Decode {
        format,
        source_size: size,
        selected: selected.map(str::to_owned),
        stream_name: stream_name(path, format)?,
        password: matches!(format, Format::Zip | Format::SevenZip | Format::Rar)
            .then(|| crate::utils::archive_password::for_archive(path))
            .flatten(),
        volumes: volumes.later_sizes(),
        manifest_only: false,
        repeats: format == Format::Zip && links.refuses(),
        limits,
    };
    let started = std::time::Instant::now();
    let result = platform().run_archive_io_worker(operation, &control, &mut |frame| {
        frame.validate()?;
        match frame.message {
            Message::Read {
                source: id,
                offset,
                length,
            } => {
                crate::utils::archive_mutation_test::checkpoint(
                    crate::utils::archive_mutation_test::Stage::BrokerBeforeSourceRead,
                    path,
                    target.path(),
                )?;
                return volumes.serve(id, offset, length);
            }
            Message::Decoded { bytes } => {
                if bytes == 0 || bytes > MAX_BLOCK as u64 {
                    return Err(invalid());
                }
                decoded = decoded
                    .checked_add(bytes)
                    .filter(|n| *n <= decoded_limit)
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            crate::models::error::ArchiveLimitFailure {
                                kind: crate::models::error::ArchiveLimitKind::Decoded,
                                limit: decoded_limit,
                            },
                        )
                    })?;
                return Ok(ack());
            }
            _ => {}
        }
        if let Message::Entry { entry } = &frame.message {
            if state.holds(&entry.name) {
                links.repeated(&entry.name)?;
            }
        }
        state.accept(&frame)?;
        completion.advance(target, &mut file_finished)?;
        if let Some(verifier) = &mut fidelity {
            match &frame.message {
                Message::Entry { entry } => verifier.entry(entry)?,
                Message::Begin { id } => verifier.begin(*id)?,
                Message::Chunk { id, .. } => verifier.chunk(*id, &frame.data)?,
                Message::End { id } => verifier.end(*id)?,
                Message::Finished => verifier.finish()?,
                _ => {}
            }
        }
        match &frame.message {
            Message::Entry { entry } => {
                links.announced(entry)?;
                if let Some(op) = op {
                    let mut op = op.lock().unwrap();
                    op.total_files += 1;
                    if selected.is_none()
                        || relative_archive_path(&entry.name)?
                            == relative_archive_path(selected.unwrap())?
                    {
                        op.total_bytes += entry.size;
                        if fidelity.is_none() {
                            announced.add(entry.size);
                        }
                    }
                }
            }
            Message::Begin { id } => {
                announced.begin();
                let entry = state.entry(*id)?;
                let path = target.path().join(place(entry)?);
                if let Some(op) = op {
                    op.lock().unwrap().current_file = Some(path.to_string_lossy().into_owned());
                }
                if entry.directory {
                    target.ensure_directory(&path)?;
                    if let Some(modes) = modes.filter(|_| path != target.path()) {
                        unless_refused(&path, target.set_mode(&path, modes.first(entry)));
                    }
                } else if entry.special.is_none() {
                    let file = target.create_file(&path)?;
                    if let Some(modes) = modes {
                        let set = platform().set_created_mode(&file, modes.first(entry));
                        unless_refused(&path, set);
                    }
                    output = Some(file);
                }
            }
            Message::Chunk { id, .. } => {
                let entry = state.entry(*id)?;
                let path = target.path().join(place(entry)?);
                if entry.special.is_some() {
                    links.read(&frame.data);
                } else {
                    let file = output.as_mut().ok_or_else(invalid)?;
                    write_block(target, &path, file, &frame.data)?;
                }
                if let Some(op) = op {
                    FileOperationManager::archive_progress(op, frame.data.len() as u64);
                }
            }
            Message::End { id } => {
                let entry = state.entry(*id)?;
                let path = target.path().join(place(entry)?);
                if entry.special.is_some() {
                    if let Some(data) = links.end(entry)? {
                        let mut file = target.create_file(&path)?;
                        for block in data.chunks(MAX_BLOCK) {
                            write_block(target, &path, &mut file, block)?;
                        }
                        output = Some(file);
                    }
                }
                if let Some(file) = output.take() {
                    set_dates(&file, entry)?;
                    let turbo = control()?.turbo;
                    completion.add(target, path, file, entry.size, turbo, &mut file_finished)?;
                } else {
                    // A folder waits for nothing, a link for the end.
                    file_finished();
                }
            }
            Message::Finished => {
                // The worker's result is only accepted once every file is finished.
                completion.finish(target, &mut file_finished)?;
                target.check_at(target.path())?;
            }
            Message::ManifestEnd if fidelity.is_none() => room(&announced, target.path())?,
            Message::ManifestEnd => {}
            _ => return Err(invalid()),
        }
        Ok(ack())
    });
    drop(output);
    let result = result.map_err(|error| {
        let cancelled = control().is_ok_and(|control| control.cancelled);
        completion.first_error(target, error, cancelled, &mut file_finished)
    });
    let active = match result {
        Ok(active) => active,
        Err(error) => {
            // Its helpers hold files until they end: before the caller removes any.
            drop(completion);
            return Err(error);
        }
    };
    budget.exclude_wait(started.elapsed().saturating_sub(active));
    budget.check_time()?;
    if !state.finished() {
        return Err(invalid());
    }
    let parent_check = || loop {
        let current = control()?;
        if current.cancelled {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Operation cancelled",
            ));
        }
        if !current.paused {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let checkpoint = || budget.checkpoint(&parent_check);
    if selected.is_some() {
        drop(completion);
        target.check_controlled(&mut || checkpoint())?;
        return Ok(Decoded {
            selected: links.selected(),
            ..Decoded::default()
        });
    }
    let room = limits.bytes.saturating_sub(state.written());
    let copies = ArchiveBudget::new(ArchiveLimits {
        max_bytes: room,
        ..budget.limits()
    });
    // Where a file has a single name, each hard link of the archive is a copy.
    let mut copied = Vec::new();
    let sources = std::cell::OnceCell::new();
    let Created { left, shared } = links.create(
        target,
        state.entries(),
        &checkpoint,
        &mut |target, from, to| {
            let sources = sources.get_or_init(|| {
                let named = state.entries().filter_map(|entry| {
                    let path = relative_archive_path(&entry.name).ok()?;
                    Some((name_key(&path), entry))
                });
                named.collect::<HashMap<_, &Entry>>()
            });
            let entry: &Entry = sources
                .get(&name_key(Path::new(from)))
                .ok_or_else(invalid)?;
            let (from, to) = (target.path().join(from), target.path().join(to));
            let mut input = target.open_file(&from)?;
            let mut file = target.create_file(&to)?;
            if let Some(modes) = modes {
                unless_refused(&to, platform().set_created_mode(&file, modes.first(entry)));
            }
            copies.copy(&mut input, &mut file, &checkpoint)?;
            set_dates(&file, entry)?;
            copied.push((to.clone(), entry));
            completion.add(target, to, file, entry.size, false, &mut || {})
        },
    )?;
    drop(completion);
    target.check_controlled(&mut || checkpoint())?;
    // Last, with nothing left that could fail: a folder closed to its owner could not be
    // emptied. The deepest first, as closing a folder closes the way to those it holds.
    let mut aside = HashMap::new();
    if let (Some(modes), LinkPolicy::Create | LinkPolicy::Aside(_)) = (modes, &policy) {
        let mut last = Vec::new();
        for entry in state.entries() {
            let path = target.path().join(relative_archive_path(&entry.name)?);
            if entry.special.is_none() && path != target.path() {
                last.push((path, entry));
            }
        }
        last.extend(copied);
        last.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
        for (path, entry) in last {
            let Some(mode) = modes.last(entry) else {
                continue;
            };
            if matches!(policy, LinkPolicy::Create) {
                unless_refused(&path, target.set_mode(&path, mode));
            } else {
                aside.insert(path, mode);
            }
        }
    }
    let mut records = Records::default();
    if matches!(policy, LinkPolicy::Hold(..)) {
        let members = state.entries().map(|entry| {
            let kept = Kept {
                mode: (format.is_tar() || entry.mode != 0).then_some(entry.mode),
                modified: entry.modified,
                created: entry.created,
                accessed: entry.accessed,
                group: None,
            };
            relative_archive_path(&entry.name).map(|path| (path, kept))
        });
        records = Records::new(members.collect::<io::Result<Vec<_>>>()?.into_iter());
        for (source, path) in &shared {
            records.same_file(Path::new(source), Path::new(path));
        }
    }
    Ok(Decoded {
        left,
        selected: None,
        records,
        modes: aside,
    })
}

fn write_block(target: &OwnedTree, path: &Path, file: &mut File, data: &[u8]) -> io::Result<()> {
    target.before_cache_write(path, file, data)?;
    file.write_all(data)?;
    target.cache_write_observed(path)
}

fn set_dates(file: &File, entry: &Entry) -> io::Result<()> {
    let mut times = std::fs::FileTimes::new();
    if let Some(time) = entry.modified {
        times = times.set_modified(time.system()?);
    }
    if let Some(time) = entry.accessed {
        times = times.set_accessed(time.system()?);
    }
    oxyde_core::utils::file_dates::apply(file, times)
}
