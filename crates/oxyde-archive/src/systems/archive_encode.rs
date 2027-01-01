//! Encoder resources are the admitted source plan and one parent-owned private writer.
use super::{
    archive_io::{controls, format, limits},
    archive_members::Kept,
    archive_questions::{Failed, Questions},
    compression_sources::Entry as Planned,
    file_ops::{FailedStep, FileOpType, FileOperation, FileOperationManager},
    path_parents::HeldParents,
    sources_ahead::{alongside, Ahead},
};
use crate::{
    platform::platform,
    utils::{
        archive_io_protocol::{
            encode_memory, invalid, is_held, Entry, Format, Frame, Limits, Message, Operation,
            Quality, Special, Timestamp, MAX_BLOCK,
        },
        archive_io_state::ExtractionState,
        archive_limits::ArchiveBudget,
        archive_security::relative_archive_path,
    },
};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

struct Source {
    _parents: HeldParents,
    file: File,
    /// Of a link, instead of the content of `file`.
    target: Option<Vec<u8>>,
    entry: Entry,
    read: u64,
    active: bool,
    hash: Option<blake3::Hasher>,
}

pub(super) fn source_failure(error: io::Error) -> io::Error {
    if let Some(mut value) =
        crate::models::error::ArchiveLimitFailure::from_message(&error.to_string())
    {
        if value.kind == crate::models::error::ArchiveLimitKind::Bytes {
            value.kind = crate::models::error::ArchiveLimitKind::SourceBytes;
            return io::Error::new(error.kind(), value);
        }
    }
    error
}

/// What becomes of a request about a source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    First,
    /// It failed, and the user has it tried again.
    Again,
    /// It failed, and the archive goes without it.
    Left,
}

/// Opens `planned`, which has to be what was planned.
fn opened(
    planned: &Planned,
    retained: Option<&HashMap<PathBuf, &File>>,
) -> io::Result<(HeldParents, File)> {
    let (parents, file) = planned.open(retained)?;
    let metadata = file.metadata()?;
    let changed = metadata.is_dir() != planned.source.is_dir()
        || (!metadata.is_dir() && metadata.len() != planned.source.size());
    if changed && !planned.source.is_link() {
        return Err(crate::models::error::SourceSelectionFailure::changed(
            planned.source.path(),
        ));
    }
    Ok((parents, file))
}

/// What the archive tells of `planned`: what another one told of it, or its file.
fn described(id: u64, planned: &Planned, file: &File, format: Format) -> io::Result<Entry> {
    let tar = format.is_tar();
    let metadata = file.metadata()?;
    let special = planned.link.as_ref().map(|(kind, _)| *kind);
    let stamp =
        |time: io::Result<std::time::SystemTime>| time.ok().map(Timestamp::from_system).transpose();
    let mode = match (&planned.kept, special) {
        (Some(Kept { mode, .. }), _) if mode.is_some() || !tar => mode.unwrap_or(0),
        (_, Some(_)) => 0o777,
        // Windows has none: only a TAR must give some.
        (None, None) if !tar && cfg!(windows) => 0,
        _ => {
            let mut header = tar::Header::new_gnu();
            header.set_metadata(&metadata);
            header.mode()? & 0o7777
        }
    };
    let extras = planned.kept.as_ref().and_then(|kept| kept.extras.as_ref());
    let mut extras = extras.and_then(|extras| extras.stored_in(format));
    // The codec, as many programs, reads the PAX records by lines: those of this member would
    // hold its name or its target.
    let target = planned.link.as_ref().map_or(&[][..], |(_, target)| target);
    if planned.name.contains('\n') || target.contains(&b'\n') {
        if let Some(extras) = &mut extras {
            extras.records.clear();
        }
    }
    let (modified, created, accessed) = match &planned.kept {
        Some(kept) => (kept.modified, kept.created, kept.accessed),
        None => (
            stamp(metadata.modified())?,
            stamp(metadata.created())?,
            stamp(metadata.accessed())?,
        ),
    };
    Ok(Entry {
        id,
        name: planned.name.clone(),
        directory: planned.source.is_dir(),
        size: planned.size(),
        mode,
        special,
        modified,
        created,
        accessed,
        extras: extras.and_then(|extras| extras.stored_in(format)),
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    path: &Path,
    entries: &[Planned],
    retained: Option<&HashMap<PathBuf, &File>>,
    expected: Option<&HashMap<PathBuf, crate::platform::FileIdentity>>,
    comment: Vec<u8>,
    output: &mut File,
    budget: &ArchiveBudget,
    op: &Arc<Mutex<FileOperation>>,
) -> io::Result<()> {
    let (cancel, pause) = {
        let locked = op.lock().unwrap();
        (locked.cancel_flag.clone(), locked.pause_flag.clone())
    };
    // A new archive goes without what cannot be read, if the user agrees. A rebuilt one reads its
    // own files again.
    let asks = retained.is_none() && op.lock().unwrap().op_type == FileOpType::Compress;
    let mut questions = if asks {
        Questions::new(op, path.parent().unwrap_or(path), None, path)
    } else {
        Questions::default()
    };
    let mut pending: Option<Frame> = None;
    let waiting = questions.waiting();
    let flags = controls(Some(op));
    let control = || flags().map(|control| Questions::held(&waiting, control));
    let _io_cancellation = platform().watch_broker_io(
        budget.remaining()?,
        cancel.clone(),
        vec![pause.clone(), questions.waiting()],
    )?;
    let ahead = if asks {
        let sources = op.lock().unwrap().sources.clone();
        Ahead::new(entries, &sources, [pause, cancel])
    } else {
        None
    };
    let verify_tar = format(path)? == crate::utils::archive_io_protocol::Format::Tar;
    // The others are read again whole when they hold links.
    let verify_links = !verify_tar && entries.iter().any(|entry| entry.link.is_some());
    let mut expected_records = Vec::new();
    let mut written = Vec::new();
    let raw = entries.iter().try_fold(0u64, |total, entry| {
        total.checked_add(entry.size()).ok_or_else(invalid)
    })?;
    // Deflate without a stored fallback grows incompressible data by up to one bit per
    // byte (5 % measured on executables): the bound follows the size, not a fixed margin.
    let output_limit = raw
        .checked_add(raw / 8)
        .and_then(|n| n.checked_add(64 * 1024 * 1024))
        .and_then(|n| n.checked_add((entries.len() as u64).checked_mul(4096)?))
        .ok_or_else(invalid)?;
    let mut limits = limits(budget.limits());
    limits.seconds = budget.remaining()?.as_secs().saturating_add(1);
    let quality = match op.lock().unwrap().compression_quality.as_str() {
        "fast" => Quality::Fast,
        "best" => Quality::Best,
        _ => Quality::Normal,
    };
    let format = format(path)?;
    // A rebuild keeps the password the archive was opened with; a new archive gets
    // the one its dialog gave the operation, never one remembered for another archive
    // of that name.
    let password = matches!(
        format,
        crate::utils::archive_io_protocol::Format::Zip
            | crate::utils::archive_io_protocol::Format::SevenZip
    )
    .then(|| {
        let (given, new) = {
            let op = op.lock().unwrap();
            (
                crate::utils::archive_password::from_context(&op.archive_context),
                op.op_type == super::file_ops::FileOpType::Compress,
            )
        };
        if new {
            given
        } else {
            given.or_else(|| crate::utils::archive_password::for_archive(path))
        }
    })
    .flatten();
    let operation = Operation::Encode {
        format,
        quality,
        entries: entries.len() as u64,
        output_limit,
        memory: encode_memory(format),
        password: password.clone(),
        comment: if format == Format::Zip {
            comment
        } else {
            Vec::new()
        },
        limits,
    };
    let mut source: Option<Source> = None;
    let mut next = 0u64;
    let mut flushed = false;
    let mut finished = false;
    let started = Instant::now();
    let mut serve = |frame: &Frame, turn: Turn| -> io::Result<Frame> {
        if finished {
            return Err(invalid());
        }
        match frame.message {
            Message::Source { id } => {
                if id != next || source.is_some() {
                    return Err(invalid());
                }
                if turn == Turn::Left {
                    next = next.checked_add(1).ok_or_else(invalid)?;
                    return Ok(Frame::new(Message::Absent { id }));
                }
                let planned = entries.get(id as usize).ok_or_else(invalid)?;
                let (parents, file) = match &ahead {
                    Some(ahead) => ahead.turn(id as usize, || opened(planned, retained)),
                    None => opened(planned, retained),
                }?;
                if let Some(expected) = expected {
                    if expected.get(&planned.source.resolved_path())
                        != Some(&platform().file_identity(&file)?)
                    {
                        return Err(crate::models::error::SourceSelectionFailure::changed(
                            planned.source.path(),
                        ));
                    }
                }
                let entry = described(id, planned, &file, format)?;
                entry.validate()?;
                let target = planned.link.as_ref().map(|(_, target)| target.clone());
                if verify_links {
                    written.push((entry.clone(), target.clone()));
                }
                op.lock().unwrap().current_file =
                    Some(planned.source.path().to_string_lossy().into_owned());
                source = Some(Source {
                    _parents: parents,
                    file,
                    target,
                    entry: entry.clone(),
                    read: 0,
                    active: false,
                    hash: verify_tar.then(blake3::Hasher::new),
                });
                return Ok(Frame::new(Message::Entry { entry }));
            }
            Message::Begin { id } => {
                let source = source.as_mut().ok_or_else(invalid)?;
                if source.entry.id != id || source.active {
                    return Err(invalid());
                }
                source.active = true;
            }
            Message::Read {
                source: id,
                offset,
                length,
            } => {
                let source = source.as_mut().ok_or_else(invalid)?;
                if !source.active
                    || source.entry.directory
                    || id != source.entry.id
                    || offset != source.read
                    || length == 0
                    || length as usize > MAX_BLOCK
                    || offset
                        .checked_add(length as u64)
                        .is_none_or(|end| end > source.entry.size)
                {
                    return Err(invalid());
                }
                match turn {
                    Turn::First => {}
                    Turn::Again => {
                        let planned = entries.get(id as usize).ok_or_else(invalid)?;
                        let (parents, file) = opened(planned, retained)?;
                        let entry = Entry {
                            accessed: source.entry.accessed,
                            ..described(id, planned, &file, format)?
                        };
                        if entry != source.entry {
                            return Err(crate::models::error::SourceSelectionFailure::changed(
                                planned.source.path(),
                            ));
                        }
                        (source._parents, source.file) = (parents, file);
                    }
                    // The archive holds its beginning.
                    Turn::Left => return Err(FileOperation::begin_again()),
                }
                crate::utils::archive_mutation_test::checkpoint(
                    crate::utils::archive_mutation_test::Stage::BrokerBeforeSourceRead,
                    source._parents.resolved_directory(),
                    path,
                )?;
                let mut data = vec![0; length as usize];
                match &source.target {
                    // Checked against the size above, which is that of the target.
                    Some(target) => {
                        data.copy_from_slice(&target[offset as usize..][..length as usize])
                    }
                    None => {
                        source.file.seek(SeekFrom::Start(offset))?;
                        source.file.read_exact(&mut data)?;
                    }
                }
                if let Some(hash) = &mut source.hash {
                    hash.update(&data);
                }
                source.read += length as u64;
                FileOperationManager::archive_progress(op, length as u64);
                return Ok(Frame::data(Message::Bytes { source: id, offset }, data));
            }
            Message::End { id } => {
                let source_ref = source.as_ref().ok_or_else(invalid)?;
                if !source_ref.active
                    || source_ref.entry.id != id
                    || source_ref.read != source_ref.entry.size
                {
                    return Err(invalid());
                }
                if verify_tar {
                    let entry = &source_ref.entry;
                    expected_records.push(crate::utils::tar_fidelity::Record {
                        replaced: false,
                        name: crate::utils::archive_security::relative_archive_path(&entry.name)?,
                        directory: entry.directory,
                        size: entry.size,
                        special: entry.special,
                        mode: entry.mode,
                        modified: Some(
                            entry
                                .modified
                                .filter(|time| time.seconds >= 0)
                                .map_or(0, |time| time.seconds),
                        ),
                        hash: source_ref.hash.as_ref().map(|hash| hash.finalize()),
                        extras: entry.extras.clone(),
                    });
                }
                source.take();
                next = next.checked_add(1).ok_or_else(invalid)?;
                op.lock().unwrap().processed_files += 1;
            }
            Message::Write { offset } => {
                if frame.data.is_empty() {
                    return Err(invalid());
                }
                if offset
                    .checked_add(frame.data.len() as u64)
                    .is_none_or(|end| end > output_limit)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        crate::models::error::ArchiveLimitFailure {
                            kind: crate::models::error::ArchiveLimitKind::EncodedBytes,
                            limit: output_limit,
                        },
                    ));
                }
                output.seek(SeekFrom::Start(offset))?;
                output.write_all(&frame.data)?;
                flushed = false;
            }
            Message::Flush => {
                output.flush()?;
                flushed = true;
            }
            Message::Finished => {
                if source.is_some() || next != entries.len() as u64 || !flushed {
                    return Err(invalid());
                }
                finished = true;
            }
            _ => return Err(invalid()),
        }
        Ok(Frame::new(Message::Ack {
            pause: false,
            turbo: false,
        }))
    };
    let mut handler = |frame: Frame| {
        let (frame, mut turn) = if matches!(frame.message, Message::Resume { .. }) {
            let turn = if questions.answer()? {
                Turn::Again
            } else {
                Turn::Left
            };
            (pending.take().ok_or_else(invalid)?, turn)
        } else {
            frame.validate()?;
            (frame, Turn::First)
        };
        loop {
            let error = match serve(&frame, turn) {
                Err(error) if error.to_string() != invalid().to_string() => error,
                reply => return reply,
            };
            let (id, done) = match frame.message {
                Message::Source { id } if turn != Turn::Left => (id, 0),
                Message::Read { source, offset, .. } if turn != Turn::Left => (source, offset),
                _ => return Err(error),
            };
            let planned = entries.get(id as usize).ok_or_else(invalid)?;
            let failed = Failed {
                step: FailedStep::Compression,
                source: planned.source.path().to_path_buf(),
                destination: path.join(&planned.name),
                reading: true,
                size: planned.size(),
                done,
                others: entries.len() > 1,
            };
            turn = match questions.ask(failed, error) {
                Ok(true) => Turn::Again,
                Ok(false) => Turn::Left,
                Err(error) => {
                    if is_held(&error) {
                        pending = Some(frame);
                    }
                    return Err(error);
                }
            };
        }
    };
    let active = alongside(ahead.as_ref(), || {
        platform().run_archive_io_worker(operation, false, &control, &mut handler)
    })?;
    budget.exclude_wait(started.elapsed().saturating_sub(active));
    budget.check_time()?;
    if !finished || output.metadata()?.len() > output_limit {
        return Err(invalid());
    }
    if verify_tar {
        let actual = crate::utils::tar_fidelity::scan_canonical(output, budget.limits(), &|| {
            platform().check_broker_pressure()?;
            budget.checkpoint(&|| {
                FileOperationManager::archive_checkpoint(op).map_err(io::Error::other)
            })
        })?;
        if actual != expected_records {
            return Err(crate::utils::tar_fidelity::failure());
        }
    }
    if verify_links {
        #[cfg(not(test))]
        crate::utils::archive_mutation_test::encoded(output)?;
        verify(format, &written, password, output, limits, budget, op)?;
    }
    Ok(())
}

/// Reads a new archive that holds links as any program would: each member must be there, with
/// the kind, the permissions and the target it was given. Before it replaces another, or the
/// links it stores leave the disk.
fn verify(
    format: Format,
    written: &[(Entry, Option<Vec<u8>>)],
    password: Option<crate::utils::archive_password::ArchiveSecret>,
    output: &mut File,
    limits: Limits,
    budget: &ArchiveBudget,
    op: &Arc<Mutex<FileOperation>>,
) -> io::Result<()> {
    let failure = crate::utils::tar_fidelity::failure;
    let mut expected: HashMap<_, _> = written
        .iter()
        .map(|(entry, target)| Ok((relative_archive_path(&entry.name)?, (entry, target))))
        .collect::<io::Result<_>>()?;
    let size = output.metadata()?.len();
    let limits = Limits {
        seconds: budget.remaining()?.as_secs().saturating_add(1),
        ..limits
    };
    let operation = Operation::Decode {
        format,
        source_size: size,
        selected: None,
        stream_name: None,
        password,
        volumes: Vec::new(),
        manifest_only: false,
        repeats: false,
        last_names: false,
        skips: false,
        extras: false,
        limits,
    };
    let mut state = ExtractionState::new(limits, None, !format.is_tar())?;
    let mut target = Vec::new();
    let mut decoded = 0u64;
    let started = Instant::now();
    let active =
        platform().run_archive_io_worker(operation, false, &controls(Some(op)), &mut |frame| {
            frame.validate()?;
            match &frame.message {
                Message::Read {
                    source: 0,
                    offset,
                    length,
                } if *length as usize <= MAX_BLOCK
                    && offset
                        .checked_add(u64::from(*length))
                        .is_some_and(|end| end <= size) =>
                {
                    let mut data = vec![0; *length as usize];
                    output.seek(SeekFrom::Start(*offset))?;
                    output.read_exact(&mut data)?;
                    let offset = *offset;
                    return Ok(Frame::data(Message::Bytes { source: 0, offset }, data));
                }
                Message::Decoded { bytes } => {
                    decoded = decoded.saturating_add(*bytes);
                    if decoded > limits.decoded {
                        return Err(failure());
                    }
                }
                // All of it is there and nothing proves it: it may replace nothing.
                Message::Unverified => return Err(failure()),
                message => {
                    state.accept(&frame)?;
                    match message {
                        Message::Chunk { id, .. } if state.entry(*id)?.special.is_some() => {
                            target.extend_from_slice(&frame.data);
                        }
                        Message::End { id } => {
                            let read = state.entry(*id)?;
                            let (entry, link) = expected
                                .remove(&relative_archive_path(&read.name)?)
                                .ok_or_else(failure)?;
                            // One without permissions says nothing outside a TAR.
                            let mode = if format.is_tar() || entry.mode & 0o777 != 0 {
                                entry.mode
                            } else {
                                0
                            };
                            if (read.directory, read.size, read.special)
                                != (entry.directory, entry.size, entry.special)
                                || (read.mode != mode
                                    && entry.special != Some(Special::WindowsLink))
                                || std::mem::take(&mut target) != link.as_deref().unwrap_or(&[])
                            {
                                return Err(failure());
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        })?;
    budget.exclude_wait(started.elapsed().saturating_sub(active));
    budget.check_time()?;
    if !state.finished() || !expected.is_empty() {
        return Err(failure());
    }
    Ok(())
}
