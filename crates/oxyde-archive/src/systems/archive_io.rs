//! Parent-owned files and destinations for the headless archive codecs.
use super::archive_links::{Content, Created, Left, LinkPolicy, Links, ViewUse};
use super::archive_members::{Kept, Records};
use super::archive_owned_tree::OwnedTree;
use super::archive_questions::{Failed, Questions};
use super::archive_unchanged::Unchanged;
use super::file_ops::{Announced, FailedStep, FileOperation, FileOperationManager};
use super::output_completion::Completion;
use super::output_durability::Durability;
use crate::{
    models::error::MemberLeft,
    platform::platform,
    utils::{
        archive::ArchiveFormat,
        archive_io_protocol::{
            invalid, is_held, Control, Entry, Format, Frame, Limits, Message, Operation, MAX_BLOCK,
        },
        archive_io_state::{name_key, ExtractionState},
        archive_limits::{ArchiveBudget, ArchiveLimits},
        archive_security::relative_archive_path,
    },
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Seek, SeekFrom, Write},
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
    platform().watch_broker_io(remaining, cancel, vec![pause])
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
    /// All is there, and nothing proves it: the end of the archive is damaged or missing.
    pub unverified: bool,
}

/// One member decoded alone.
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
    let format = format(path)?;
    // The only file of a single stream is the whole extraction.
    let asks = matches!(policy, LinkPolicy::Create | LinkPolicy::Aside(_))
        && !matches!(format, Format::Stream(_));
    // The archive as it was chosen, then where its items are, or will be.
    let mut shown = path.to_path_buf();
    let mut place_of_all = target.path().to_path_buf();
    let mut questions = match op.filter(|_| asks) {
        Some(op) => {
            {
                let mut locked = op.lock().unwrap();
                locked.forget_left_out();
                if let Some(archive) = locked.sources.first() {
                    shown = archive.clone();
                }
                if let Some(place) = &locked.destination {
                    place_of_all = place.clone();
                }
            }
            let held = target.held_parents(&target.path().join("_"))?;
            Questions::new(op, target.path(), Some(held.directory()), &place_of_all)
        }
        None => Questions::default(),
    };
    let waiting = questions.waiting();
    let _io_cancellation =
        platform().watch_broker_io(budget.remaining()?, cancel, vec![pause, waiting.clone()])?;
    let selected = alone.map(|alone| alone.member);
    let flags = controls(op);
    let control = || {
        let mut control = Questions::held(&waiting, flags()?);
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
    let mut last_names = false;
    let mut fidelity = if format == Format::Tar {
        let mut records =
            crate::utils::tar_fidelity::scan(&mut source, budget.limits(), selected, true, &|| {
                budget.checkpoint(&checkpoint)
            })
            .map_err(crate::utils::tar_fidelity::source_error)?;
        if let Some(name) = crate::utils::tar_fidelity::keep_last(&mut records) {
            policy.repeated(&name)?;
            last_names = selected.is_none();
        }
        Some(crate::utils::tar_fidelity::Verifier::new(records))
    } else {
        // Only known once it is met: then the archive is decoded again.
        last_names = op.is_some_and(|op| op.lock().unwrap().repeats_names(path));
        None
    };
    // What it holds is compared with the room before anything is written, as soon as it is
    // listed: a compressed TAR and a RAR only list it as they go, unless it is known already.
    let mut announced = Announced::default();
    let room = |announced: &Announced, folder: &Path| match op {
        Some(op) => announced.check(op, folder).map_err(io::Error::other),
        None => Ok(()),
    };
    if let Some(verifier) = &fidelity {
        verifier.sizes().for_each(|size| announced.add(size));
        room(&announced, target.path())?;
    } else if op.is_some() && (format == Format::Rar || format.is_tar()) {
        // When the user has just browsed it, its list is still in memory.
        let secret = crate::utils::archive_password::for_archive(path);
        let member = selected.map(relative_archive_path).transpose()?;
        let sizes = super::archive_index::sizes(path, secret.as_ref(), member.as_deref());
        if let Some(sizes) = sizes {
            let mut listed = Announced::default();
            sizes.into_iter().for_each(|size| listed.add(size));
            room(&listed, target.path())?;
        }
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
    let mut output: Option<Arc<File>> = None;
    // What the extraction goes without: the frame the user decides about, the member under way
    // that was left, all of them, the folders among them, and those a view could not hold.
    // The frame a question is about, with `done` and the archive as they were then.
    let mut pending: Option<(Frame, bool, Unchanged)> = None;
    let mut skipping: Option<u64> = None;
    let mut gone: HashSet<PathBuf> = HashSet::new();
    let mut gone_folders: Vec<PathBuf> = Vec::new();
    let mut damaged: Vec<Left> = Vec::new();
    // Of the member under way: its data sent so far, and what a link that is none holds.
    let mut sent = 0u64;
    let mut stored: Option<Vec<u8>> = None;
    // Only Windows waits for the device, and only the user has a failed file written again.
    let hashes = cfg!(windows) && questions.attended();
    let mut hasher = blake3::Hasher::new();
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
                // So does a TAR that gives a name twice.
                if (selected.is_some() && format.tar_codec().is_some())
                    || last_names
                    || matches!(format, Format::Stream(_))
                {
                    2
                } else {
                    1
                },
            )
        })
        .ok_or_else(invalid)?;
    let extras = matches!(policy, LinkPolicy::Hold(..))
        && selected.is_none()
        && (matches!(format, Format::Zip | Format::SevenZip) || format.is_tar());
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
        repeats: matches!(format, Format::Zip | Format::SevenZip) && policy.names_repeated(),
        last_names,
        skips: format == Format::Zip
            && selected.is_none()
            && (questions.attended() || matches!(policy, LinkPolicy::Hold(ViewUse::Copied, _))),
        extras,
        limits,
    };
    let mut comment = None;
    let skips = matches!(operation, Operation::Decode { skips: true, .. });
    let started = std::time::Instant::now();
    // A copy of one file is an operation as any other: it may last, or be paused.
    let waited = selected.is_some() && op.is_none();
    let result = platform().run_archive_io_worker(operation, waited, &control, &mut |frame| {
        let mut answer = None;
        // What the frame asks for is done: only the files taken earlier may still fail.
        let mut done = false;
        let frame = if matches!(frame.message, Message::Resume { .. }) {
            answer = Some(questions.answer()?);
            let (frame, was_done, archive) = pending.take().ok_or_else(invalid)?;
            // The rest would come from another archive, for a TAR without a word.
            if !archive.holds()? {
                return Err(io::Error::other(
                    crate::models::error::ArchiveSourceConflict,
                ));
            }
            done = was_done;
            frame
        } else {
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
                Message::Damaged { .. } if !skips => return Err(invalid()),
                Message::Unverified if format.tar_codec().is_none() => return Err(invalid()),
                Message::Comment if extras && format == Format::Zip && comment.is_none() => {
                    comment = Some(frame.data);
                    return Ok(ack());
                }
                _ => {}
            }
            if let Message::Entry { entry } = &frame.message {
                if state.holds(&entry.name) {
                    policy.repeated(&entry.name)?;
                    if let Some(op) = op.filter(|_| format.is_tar() && !last_names) {
                        return Err(op.lock().unwrap().repeated_names(path));
                    }
                }
            }
            state.accept(&frame)?;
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
            if frame.message == Message::Unverified {
                log::warn!("The end of {} is damaged or missing", path.display());
                if policy.refuses() {
                    return Err(io::Error::other(crate::models::error::ArchiveUnverified));
                }
                return Ok(ack());
            }
            frame
        };
        let member = match &frame.message {
            Message::Begin { id }
            | Message::Chunk { id, .. }
            | Message::End { id }
            | Message::Damaged { id } => {
                let entry = state.entry(*id)?;
                Some((*id, entry, place(entry)?))
            }
            _ => None,
        };
        if let (None, Message::Begin { .. } | Message::Damaged { .. }, Some((id, entry, name))) =
            (answer, &frame.message, &member)
        {
            // Of a member that never began, where the damage is told at once.
            if matches!(frame.message, Message::Begin { .. }) {
                skipping = None;
                sent = 0;
            } else if skipping != Some(*id) && output.is_none() {
                sent = 0;
            }
            // A folder left out takes what it holds with it.
            if gone_folders.iter().any(|folder| name.starts_with(folder)) {
                skipping = Some(*id);
                gone.insert(name.clone());
                if let Some(op) = op {
                    op.lock().unwrap().discount(entry.size);
                }
            }
        }
        loop {
            // The file already written that the failure concerned, or the member under way.
            let settling = completion.failed().is_some();
            match answer.take() {
                Some(true) if settling => {}
                Some(false) if settling => {
                    if let Some(left) = completion.leave() {
                        target.remove_selected(&left, &mut || Ok(()))?;
                        let name = left.strip_prefix(target.path()).map_err(io::Error::other)?;
                        gone.insert(name.to_path_buf());
                    }
                }
                Some(false) => {
                    let (id, entry, name) = member.as_ref().ok_or_else(invalid)?;
                    drop(output.take());
                    stored = None;
                    links.forget();
                    target.remove_selected(&target.path().join(name), &mut || Ok(()))?;
                    skipping = Some(*id);
                    if entry.directory {
                        gone_folders.push(name.clone());
                    }
                    gone.insert(name.clone());
                }
                _ => {}
            }
            let result = (|| {
                completion.again(target, &checkpoint, &mut file_finished)?;
                completion.advance(target, &mut file_finished)?;
                done |= member
                    .as_ref()
                    .is_some_and(|(id, ..)| skipping == Some(*id));
                match &frame.message {
                    _ if done => {}
                    Message::Entry { entry } => {
                        links.announced(entry)?;
                        if let Some(op) = op {
                            let mut op = op.lock().unwrap();
                            if selected.is_none()
                                || relative_archive_path(&entry.name)?
                                    == relative_archive_path(selected.unwrap())?
                            {
                                op.total_files += 1;
                                op.total_bytes += entry.size;
                                if fidelity.is_none() {
                                    announced.add(entry.size);
                                }
                            }
                        }
                    }
                    Message::Begin { id } => {
                        announced.begin();
                        hasher.reset();
                        let entry = state.entry(*id)?;
                        let path = target.path().join(place(entry)?);
                        if let Some(op) = op {
                            op.lock().unwrap().current_file =
                                Some(path.to_string_lossy().into_owned());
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
                            output = Some(file.into());
                        }
                    }
                    Message::Chunk { id, offset } => {
                        let entry = state.entry(*id)?;
                        let path = target.path().join(place(entry)?);
                        if entry.special.is_some() {
                            links.read(&frame.data);
                        } else {
                            let mut file = output.as_deref().ok_or_else(invalid)?;
                            // A block that failed may be there in part.
                            if file.stream_position()? != *offset {
                                file.seek(SeekFrom::Start(*offset))?;
                            }
                            write_block(target, &path, file, &frame.data)?;
                            if hashes {
                                hasher.update(&frame.data);
                            }
                        }
                        sent += frame.data.len() as u64;
                        if let Some(op) = op {
                            FileOperationManager::archive_progress(op, frame.data.len() as u64);
                        }
                    }
                    Message::End { id } => {
                        let entry = state.entry(*id)?;
                        let path = target.path().join(place(entry)?);
                        if entry.special.is_some() {
                            if stored.is_none() && output.is_none() {
                                stored = links.end(entry)?;
                            }
                            if let Some(data) = &stored {
                                if output.is_none() {
                                    output = Some(target.create_file(&path)?.into());
                                }
                                let mut file = output.as_deref().ok_or_else(invalid)?;
                                // A try that failed may have left some of it.
                                file.seek(SeekFrom::Start(0))?;
                                for block in data.chunks(MAX_BLOCK) {
                                    write_block(target, &path, file, block)?;
                                    crate::utils::archive_mutation_test::checkpoint(
                                        crate::utils::archive_mutation_test::Stage::KeptBlockWritten,
                                        &path,
                                        target.path(),
                                    )?;
                                }
                                hasher.reset();
                                hasher.update(data);
                                stored = None;
                            }
                        }
                        if let Some(file) = &output {
                            set_dates(file, entry)?;
                            let turbo = control()?.turbo;
                            let file = file.clone();
                            let content = hashes.then(|| hasher.finalize());
                            let taken = completion.add(
                                target,
                                path.clone(),
                                file,
                                (entry.size, content),
                                turbo,
                                &mut file_finished,
                            );
                            let failed = completion.failed().map(|(failed, _)| failed);
                            if taken.is_ok() || failed == Some(&*path) {
                                output = None;
                                done = true;
                            }
                            taken?;
                        } else {
                            // A folder waits for nothing, a link for the end.
                            file_finished();
                        }
                    }
                    Message::Damaged { .. } => {
                        return Err(io::Error::other(crate::models::error::MEMBER_DAMAGED))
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
                done = true;
                // Nothing can be asked any more once the worker has finished.
                if state.all_sent() {
                    completion.finish(target, &mut file_finished)?;
                }
                Ok(())
            })();
            let Err(error) = result else {
                return Ok(ack());
            };
            if FileOperation::begins_again(&error) {
                return Err(error);
            }
            let earlier = completion.failed().is_some();
            let failed = match (completion.failed(), &member) {
                (Some((file, size)), _) => {
                    let name = file.strip_prefix(target.path()).map_err(io::Error::other)?;
                    Some((name.to_path_buf(), size, size))
                }
                (None, Some((_, entry, name))) => Some((name.clone(), entry.size, sent)),
                _ => None,
            };
            let Some((name, size, written)) = failed else {
                return Err(error);
            };
            // Nobody is asked about what a view has to hold: it is told in the end, if wanted.
            let cause = match &frame.message {
                // A file taken earlier: neither is about the member under way.
                _ if earlier => None,
                Message::Damaged { .. } => Some(MemberLeft::Damaged),
                // A name longer than the disk takes: only a view that is copied can miss it.
                _ if error.kind() == io::ErrorKind::InvalidFilename
                    && matches!(policy, LinkPolicy::Hold(ViewUse::Copied, _)) =>
                {
                    Some(MemberLeft::TooLong)
                }
                _ => None,
            };
            if let Some(cause) = cause.filter(|_| !questions.attended()) {
                damaged.push((name.to_string_lossy().replace('\\', "/"), cause));
                answer = Some(false);
                continue;
            }
            // Refilled, the volume of the private folder would not be the one shown.
            let full = matches!(
                error.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            );
            if full && matches!(policy, LinkPolicy::Aside(_)) {
                return Err(error);
            }
            let failed = Failed {
                step: FailedStep::Extraction,
                source: shown.join(&name),
                destination: place_of_all.join(&name),
                reading: false,
                size,
                done: written,
                others: state.entries().nth(1).is_some() || format.tar_codec().is_some(),
            };
            match questions.ask(failed, error) {
                Ok(again) => answer = Some(again),
                Err(error) => {
                    if is_held(&error) {
                        pending = Some((frame, done, volumes.unchanged(path)?));
                    }
                    return Err(error);
                }
            }
        }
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
            left: damaged,
            selected: links.selected(),
            unverified: state.unverified(),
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
    let kept = |name: &str| relative_archive_path(name).is_ok_and(|path| !gone.contains(&path));
    links.retain(|path| !gone_folders.iter().any(|folder| path.starts_with(folder)));
    let Created { mut left, shared } = links.create(
        target,
        state.entries().filter(|entry| kept(&entry.name)),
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
            completion.add(
                target,
                to,
                file.into(),
                (entry.size, None),
                false,
                &mut || {},
            )
        },
    )?;
    drop(completion);
    left.extend(damaged);
    target.check_controlled(&mut || checkpoint())?;
    // Last, with nothing left that could fail: a folder closed to its owner could not be
    // emptied. The deepest first, as closing a folder closes the way to those it holds.
    let mut aside = HashMap::new();
    if let (Some(modes), LinkPolicy::Create | LinkPolicy::Aside(_)) = (modes, &policy) {
        let mut last = Vec::new();
        for entry in state.entries() {
            let path = target.path().join(relative_archive_path(&entry.name)?);
            if entry.special.is_none() && path != target.path() && kept(&entry.name) {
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
                extras: entry.extras.as_deref().cloned().map(Arc::new),
            };
            relative_archive_path(&entry.name).map(|path| (path, kept))
        });
        let members = members.collect::<io::Result<Vec<_>>>()?;
        records = Records::new(members.into_iter(), comment.unwrap_or_default());
        for (source, path) in &shared {
            records.same_file(Path::new(source), Path::new(path));
        }
    }
    Ok(Decoded {
        left,
        selected: None,
        records,
        modes: aside,
        unverified: state.unverified(),
    })
}

fn write_block(target: &OwnedTree, path: &Path, mut file: &File, data: &[u8]) -> io::Result<()> {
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
