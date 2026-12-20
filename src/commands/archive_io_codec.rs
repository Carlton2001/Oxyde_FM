//! Filesystem-free archive codecs. The broker owns every input and output object.
use crate::models::error::ArchivePasswordFailure;
use crate::models::CommandError;
use crate::utils::archive_io_protocol::{
    invalid, Entry, Format, Frame, Limits, Message, Operation, Quality, Timestamp, MAX_BLOCK,
};
use crate::utils::archive_io_stream::{Connection, Exchange, Reader, WindowReader, Writer};
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits, BudgetReader};
use crate::utils::archive_password::{self, ArchiveSecret};
use crate::utils::archive_security::relative_archive_path;
use std::io::{self, Read, Seek, Write};
use std::time::Duration;

mod encode;
use encode::encode;
pub(crate) mod zip_time;

fn request<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<Frame> {
    connection.lock().map_err(|_| invalid())?.exchange(frame)
}
fn notify<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<()> {
    let reply = request(connection, frame)?;
    if reply
        != Frame::new(Message::Ack {
            pause: false,
            turbo: false,
        })
    {
        return Err(invalid());
    }
    Ok(())
}
pub(super) fn notify_frame<T: Exchange>(
    connection: &Connection<T>,
    frame: Frame,
) -> io::Result<()> {
    notify(connection, frame)
}
fn archive_limits(limits: Limits) -> io::Result<ArchiveLimits> {
    Ok(ArchiveLimits {
        max_entries: limits.entries.try_into().map_err(|_| invalid())?,
        max_bytes: limits.bytes,
        max_depth: limits.depth.try_into().map_err(|_| invalid())?,
        max_duration: Duration::from_secs(limits.seconds),
        max_decoded: Some(limits.decoded),
    })
}
fn empty_entry(id: u64, name: String, directory: bool, size: u64) -> Entry {
    Entry {
        id,
        name,
        directory,
        size: if directory { 0 } else { size },
        modified: None,
        created: None,
        accessed: None,
        mode: if directory { 0o755 } else { 0o644 },
    }
}
fn metadata<T: Exchange>(connection: &Connection<T>, id: u64) -> io::Result<Entry> {
    let frame = request(connection, Frame::new(Message::Source { id }))?;
    let Message::Entry { entry } = frame.message else {
        return Err(invalid());
    };
    if entry.id != id || !frame.data.is_empty() {
        return Err(invalid());
    }
    entry.validate()?;
    Ok(entry)
}

struct ChunkWriter<'a, T> {
    connection: &'a Connection<T>,
    id: u64,
    offset: u64,
}

/// Reports decoded bytes to the broker by blocks of `MAX_BLOCK`, plus the rest
/// at the end of the stream: a report per read would cost two round trips for
/// each 512-byte TAR header. A stream left before its end, as TAR leaves its
/// zero blocks, reports less than one block too few; the worker's own budget
/// still counts every byte.
struct ReportedReader<'a, R, T> {
    reader: R,
    connection: &'a Connection<T>,
    pending: u64,
}
impl<'a, R, T> ReportedReader<'a, R, T> {
    fn new(reader: R, connection: &'a Connection<T>) -> Self {
        Self {
            reader,
            connection,
            pending: 0,
        }
    }
}
impl<R: Read, T: Exchange> Read for ReportedReader<'_, R, T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(bytes)?;
        self.pending += count as u64;
        while self.pending >= MAX_BLOCK as u64 || (count == 0 && self.pending != 0) {
            let reported = self.pending.min(MAX_BLOCK as u64);
            notify(
                self.connection,
                Frame::new(Message::Decoded { bytes: reported }),
            )?;
            self.pending -= reported;
        }
        Ok(count)
    }
}

/// Codecs and TAR read their source in small pieces, and each request to the
/// broker is a round trip: read it by blocks of `MAX_BLOCK`.
fn source<T: Exchange>(connection: &Connection<T>, size: u64) -> WindowReader<Reader<T>> {
    WindowReader::new(Reader::new(connection.clone(), 0, size), MAX_BLOCK)
}
impl<T: Exchange> Write for ChunkWriter<'_, T> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len().min(MAX_BLOCK);
        if count == 0 {
            return Ok(0);
        }
        notify(
            self.connection,
            Frame::data(
                Message::Chunk {
                    id: self.id,
                    offset: self.offset,
                },
                bytes[..count].to_vec(),
            ),
        )?;
        self.offset = self.offset.checked_add(count as u64).ok_or_else(invalid)?;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn copy_entry<T: Exchange>(
    connection: &Connection<T>,
    entry: &Entry,
    input: &mut (impl Read + ?Sized),
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<()> {
    notify(connection, Frame::new(Message::Begin { id: entry.id }))?;
    if !entry.directory {
        let mut writer = ChunkWriter {
            connection,
            id: entry.id,
            offset: 0,
        };
        if budget.copy(input, &mut writer, checkpoint)? != entry.size {
            return Err(invalid());
        }
    }
    notify(connection, Frame::new(Message::End { id: entry.id }))
}

pub fn run<T: Exchange + Send + 'static>(
    connection: Connection<T>,
    operation: Operation,
) -> Result<(), CommandError> {
    let limits = match &operation {
        Operation::Decode { limits, .. } | Operation::Encode { limits, .. } => *limits,
    };
    let budget = ArchiveBudget::new(archive_limits(limits)?);
    let checkpoint = || notify(&connection, Frame::new(Message::Checkpoint));
    match operation {
        Operation::Encode {
            format,
            quality,
            entries,
            output_limit,
            password,
            ..
        } => {
            // Codec finish/MT backpressure can spend seconds computing without an
            // I/O request. Keep the control conversation alive during that work.
            std::thread::scope(|scope| -> Result<(), CommandError> {
                let encoder_connection = connection.clone();
                let handle = scope.spawn(move || {
                    let budget = ArchiveBudget::new(archive_limits(limits)?);
                    let checkpoint =
                        || notify(&encoder_connection, Frame::new(Message::Checkpoint));
                    encode(
                        &encoder_connection,
                        format,
                        quality,
                        entries,
                        output_limit,
                        password.as_ref(),
                        &budget,
                        &checkpoint,
                    )
                });
                while !handle.is_finished() {
                    checkpoint()?;
                    std::thread::sleep(Duration::from_millis(20));
                }
                handle
                    .join()
                    .map_err(|_| io::Error::other("Archive encoder panicked"))?
            })?;
        }
        Operation::Decode {
            format: Format::Stream(codec),
            source_size,
            selected,
            stream_name,
            ..
        } => {
            decode_stream(
                &connection,
                codec,
                source_size,
                stream_name.as_deref().ok_or_else(invalid)?,
                selected.as_deref(),
                &budget,
                &checkpoint,
            )?;
        }
        Operation::Decode {
            format: Format::Rar,
            source_size,
            selected,
            password,
            volumes,
            manifest_only,
            ..
        } => {
            super::archive_rar::decode(
                &connection,
                &super::archive_rar::Sources {
                    first: source_size,
                    later: &volumes,
                    manifest_only,
                },
                selected
                    .as_deref()
                    .map(relative_archive_path)
                    .transpose()?
                    .as_deref(),
                password.as_ref(),
                &budget,
                &checkpoint,
            )?;
        }
        Operation::Decode {
            format,
            source_size,
            selected,
            password,
            ..
        } => {
            decode(
                &connection,
                format,
                source_size,
                selected.as_deref(),
                password.as_ref(),
                &budget,
                &checkpoint,
            )?;
        }
    }
    notify(&connection, Frame::new(Message::Finished))?;
    Ok(())
}

fn decode<T: Exchange + Send + 'static>(
    connection: &Connection<T>,
    format: Format,
    size: u64,
    selected: Option<&str>,
    password: Option<&ArchiveSecret>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let requested = selected.map(relative_archive_path).transpose()?;
    match format {
        Format::Zip => {
            let mut archive =
                zip::ZipArchive::new(source(connection, size)).map_err(io::Error::other)?;
            budget.check_entry_count(archive.len())?;
            let mut selection = None;
            for index in 0..archive.len() {
                budget.checkpoint(checkpoint)?;
                let entry = archive.by_index_raw(index).map_err(io::Error::other)?;
                if entry
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
                {
                    return Err(invalid().into());
                }
                let mut meta = empty_entry(
                    index as u64,
                    entry.name().map_err(io::Error::other)?.into_owned(),
                    entry.is_dir(),
                    entry.size(),
                );
                meta.modified = zip_time::from_zip(&entry);
                let chosen = requested.as_ref().is_none_or(|requested| {
                    relative_archive_path(&meta.name).is_ok_and(|path| path == *requested)
                });
                budget.entry(&meta.name, if chosen { meta.size } else { 0 })?;
                if requested.is_some() && chosen {
                    if selection.is_some() || meta.directory {
                        return Err(invalid().into());
                    }
                    selection = Some(index);
                }
                notify(connection, Frame::new(Message::Entry { entry: meta }))?;
            }
            if requested.is_some() && selection.is_none() {
                return Err(invalid().into());
            }
            notify(connection, Frame::new(Message::ManifestEnd))?;
            // Set once a member decoded with the password: a later checksum error is damage.
            let mut password_proven = false;
            for index in 0..archive.len() {
                if requested.is_some() && selection != Some(index) {
                    continue;
                }
                let encrypted = archive
                    .by_index_raw(index)
                    .map_err(io::Error::other)?
                    .encrypted();
                let opened = match (encrypted, password) {
                    (true, Some(password)) => {
                        archive.by_index_decrypt(index, password.expose().as_bytes())
                    }
                    _ => archive.by_index(index),
                };
                let mut entry =
                    opened.map_err(|error| match archive_password::zip_failure(&error) {
                        Some(failure) => CommandError::from(failure),
                        None => io::Error::other(error).into(),
                    })?;
                let mut meta = empty_entry(
                    index as u64,
                    entry.name().map_err(io::Error::other)?.into_owned(),
                    entry.is_dir(),
                    entry.size(),
                );
                meta.modified = zip_time::from_zip(&entry);
                let copied = copy_entry(connection, &meta, &mut entry, budget, checkpoint);
                // ZipCrypto accepts one wrong password in 256: the checksum then refuses it.
                // Once the password has decoded a member, it is the archive that is damaged,
                // and asking for the password again would never end.
                if encrypted
                    && !password_proven
                    && copied
                        .as_ref()
                        .is_err_and(|error| error.to_string().contains("Invalid checksum"))
                {
                    return Err(ArchivePasswordFailure::Wrong.into());
                }
                copied?;
                password_proven |= encrypted;
            }
        }
        Format::SevenZip => decode_seven(
            connection,
            size,
            requested.as_deref(),
            password,
            budget,
            checkpoint,
        )?,
        Format::Rar => return Err(invalid().into()),
        Format::Stream(_) => return Err(invalid().into()),
        Format::Tar
        | Format::TarGz
        | Format::TarXz
        | Format::TarBz2
        | Format::TarZst
        | Format::TarLz4
        | Format::TarLzma => {
            decode_tar(
                connection,
                format,
                size,
                requested.as_deref(),
                budget,
                checkpoint,
            )?;
        }
        Format::Iso => {
            super::archive_iso_open::stream_iso(
                source(connection, size),
                size,
                requested.as_deref(),
                budget,
                checkpoint,
                &mut |entry, input| {
                    if let Some(input) = input {
                        copy_entry(connection, entry, input, budget, checkpoint)?;
                    } else {
                        notify(
                            connection,
                            Frame::new(Message::Entry {
                                entry: entry.clone(),
                            }),
                        )?;
                    }
                    Ok(())
                },
                &mut || notify(connection, Frame::new(Message::ManifestEnd)),
            )?;
        }
    }
    Ok(())
}

fn seven_meta(id: u64, entry: &sevenz_rust2::ArchiveEntry) -> io::Result<Entry> {
    let mut meta = empty_entry(id, entry.name().into(), entry.is_directory(), entry.size());
    if entry.has_last_modified_date {
        meta.modified = Some(Timestamp::from_system(entry.last_modified_date().into())?);
    }
    if entry.has_access_date {
        meta.accessed = Some(Timestamp::from_system(entry.access_date().into())?);
    }
    if entry.has_creation_date {
        meta.created = Some(Timestamp::from_system(entry.creation_date().into())?);
    }
    meta.validate()?;
    Ok(meta)
}

fn decode_seven<T: Exchange>(
    connection: &Connection<T>,
    size: u64,
    requested: Option<&std::path::Path>,
    secret: Option<&ArchiveSecret>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let password = secret.map_or_else(
        sevenz_rust2::Password::empty,
        archive_password::seven_password,
    );
    let archive_error =
        |error| super::archive_seven_open::archive_error_with(error, secret.is_some());
    let mut source = Reader::new(connection.clone(), 0, size);
    let archive = sevenz_rust2::Archive::read(&mut source, &password).map_err(archive_error)?;
    budget.check_entry_count(archive.files.len())?;
    let mut selected = None;
    for (index, entry) in archive.files.iter().enumerate() {
        budget.checkpoint(checkpoint)?;
        super::archive_seven_open::validate_entry_type(entry)?;
        let meta = seven_meta(index as u64, entry)?;
        let chosen = requested.is_none_or(|requested| {
            relative_archive_path(entry.name()).is_ok_and(|path| path == requested)
        });
        budget.entry(entry.name(), if chosen { meta.size } else { 0 })?;
        if requested.is_some() && chosen {
            if selected.is_some() || meta.directory {
                return Err(invalid().into());
            }
            selected = Some(index);
        }
        notify(connection, Frame::new(Message::Entry { entry: meta }))?;
    }
    if requested.is_some() && selected.is_none() {
        return Err(invalid().into());
    }
    notify(connection, Frame::new(Message::ManifestEnd))?;
    if let Some(index) = selected {
        let entry = &archive.files[index];
        if !entry.has_stream {
            if entry.size() != 0 {
                return Err(invalid().into());
            }
            copy_entry(
                connection,
                &seven_meta(index as u64, entry)?,
                &mut io::empty(),
                budget,
                checkpoint,
            )?;
        } else {
            let block = archive
                .stream_map
                .file_block_index
                .get(index)
                .copied()
                .flatten()
                .filter(|block| *block < archive.blocks.len())
                .ok_or_else(invalid)?;
            let verify = !entry.has_crc && archive.blocks[block].has_crc;
            let mut found = false;
            let mut decoded = 0u64;
            sevenz_rust2::BlockDecoder::new(1, block, &archive, &password, &mut source)
                .for_each_entries(&mut |candidate, input| {
                    let mut input = BudgetReader {
                        reader: ReportedReader::new(input, connection),
                        budget,
                        checkpoint,
                    };
                    if std::ptr::eq(candidate, entry) {
                        copy_entry(
                            connection,
                            &seven_meta(index as u64, entry)?,
                            &mut input,
                            budget,
                            checkpoint,
                        )?;
                        decoded = decoded.checked_add(entry.size()).ok_or_else(invalid)?;
                        found = true;
                        Ok(verify)
                    } else {
                        let count = io::copy(&mut input, &mut io::sink())?;
                        if count != candidate.size() {
                            return Err(invalid().into());
                        }
                        decoded = decoded.checked_add(count).ok_or_else(invalid)?;
                        Ok(true)
                    }
                })
                .map_err(archive_error)?;
            if !found || (verify && decoded != archive.blocks[block].get_unpack_size()) {
                return Err(invalid().into());
            }
        }
    } else {
        // Rewind through an independent reader after preflight; no pathname reopen.
        let indices: std::collections::HashMap<_, _> = archive
            .files
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.name(), index))
            .collect();
        let mut seven =
            sevenz_rust2::ArchiveReader::new(Reader::new(connection.clone(), 0, size), password)
                .map_err(archive_error)?;
        seven.set_thread_count(1);
        seven
            .for_each_entries(|entry, input| {
                let index = *indices.get(entry.name()).ok_or_else(invalid)?;
                copy_entry(
                    connection,
                    &seven_meta(index as u64, entry)?,
                    input,
                    budget,
                    checkpoint,
                )?;
                Ok(true)
            })
            .map_err(archive_error)?;
    }
    Ok(())
}

fn tar_reader<T: Exchange + 'static>(
    connection: &Connection<T>,
    format: Format,
    size: u64,
) -> io::Result<Box<dyn Read>> {
    let source = source(connection, size);
    match format.tar_codec() {
        Some(codec) => crate::utils::archive_codec::decoder(codec, source),
        None if format == Format::Tar => Ok(Box::new(source)),
        None => Err(invalid()),
    }
}
fn tar_meta<R: Read>(id: u64, entry: &mut tar::Entry<'_, R>) -> io::Result<Entry> {
    let directory = crate::utils::tar_members::directory(entry)?.ok_or_else(invalid)?;
    let name = entry.path()?.to_str().ok_or_else(invalid)?.to_owned();
    let mut meta = empty_entry(id, name, directory, entry.size());
    meta.mode = entry.header().mode()? & 0o7777;
    meta.modified = entry
        .header()
        .mtime()
        .ok()
        .and_then(|seconds| seconds.try_into().ok())
        .map(|seconds| Timestamp { seconds, nanos: 0 });
    meta.validate()?;
    Ok(meta)
}

fn decode_tar<T: Exchange + 'static>(
    connection: &Connection<T>,
    format: Format,
    size: u64,
    requested: Option<&std::path::Path>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    if let Some(requested) = requested.filter(|_| format == Format::Tar) {
        return decode_plain_tar_selection(connection, size, requested, budget, checkpoint);
    }
    // A selected TAR uses a complete first pass, then reads only that member on
    // a fresh source cursor. The hash ties the two traversals to the selected data.
    let mut selection = None;
    let mut archive = tar::Archive::new(BudgetReader {
        reader: ReportedReader::new(tar_reader(connection, format, size)?, connection),
        budget,
        checkpoint,
    });
    for (index, entry) in crate::utils::tar_members::members(archive.entries()?).enumerate() {
        let mut entry = entry?;
        let meta = tar_meta(index as u64, &mut entry)?;
        let chosen = requested.is_none_or(|requested| {
            relative_archive_path(&meta.name).is_ok_and(|path| path == requested)
        });
        budget.entry(&meta.name, if chosen { meta.size } else { 0 })?;
        notify(
            connection,
            Frame::new(Message::Entry {
                entry: meta.clone(),
            }),
        )?;
        if requested.is_none() {
            copy_entry(connection, &meta, &mut entry, budget, checkpoint)?;
        } else if chosen {
            if selection.is_some() || meta.directory {
                return Err(invalid().into());
            }
            let mut hash = blake3::Hasher::new();
            if io::copy(&mut entry, &mut hash)? != meta.size {
                return Err(invalid().into());
            }
            selection = Some((meta, hash.finalize()));
        }
    }
    notify(connection, Frame::new(Message::ManifestEnd))?;
    if requested.is_some() {
        let (meta, hash) = selection.ok_or_else(invalid)?;
        let second = ArchiveBudget::new(budget.limits());
        let check = || budget.checkpoint(checkpoint);
        let mut archive = tar::Archive::new(BudgetReader {
            reader: ReportedReader::new(tar_reader(connection, format, size)?, connection),
            budget: &second,
            checkpoint: &check,
        });
        let mut found = false;
        for (index, entry) in crate::utils::tar_members::members(archive.entries()?).enumerate() {
            let mut entry = entry?;
            if index as u64 != meta.id {
                continue;
            }
            if tar_meta(index as u64, &mut entry)? != meta {
                return Err(invalid().into());
            }
            notify(connection, Frame::new(Message::Begin { id: meta.id }))?;
            let mut hash_writer = HashWriter {
                output: ChunkWriter {
                    connection,
                    id: meta.id,
                    offset: 0,
                },
                hash: blake3::Hasher::new(),
            };
            if budget.copy(&mut entry, &mut hash_writer, checkpoint)? != meta.size
                || hash_writer.hash.finalize() != hash
            {
                return Err(invalid().into());
            }
            notify(connection, Frame::new(Message::End { id: meta.id }))?;
            found = true;
            break;
        }
        if !found {
            return Err(invalid().into());
        }
    }
    Ok(())
}

/// One compressed file: the first pass establishes the size the manifest declares,
/// the second streams the content, tied to the first by its hash.
fn decode_stream<T: Exchange + 'static>(
    connection: &Connection<T>,
    codec: crate::utils::archive_codec::Codec,
    size: u64,
    name: &str,
    requested: Option<&str>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    if requested.is_some_and(|requested| {
        relative_archive_path(requested).ok() != relative_archive_path(name).ok()
    }) {
        return Err(invalid().into());
    }
    let mut first = BudgetReader {
        reader: ReportedReader::new(
            crate::utils::archive_codec::decoder(codec, source(connection, size))?,
            connection,
        ),
        budget,
        checkpoint,
    };
    let mut hash = blake3::Hasher::new();
    let decoded = io::copy(&mut first, &mut hash)?;
    let hash = hash.finalize();
    let meta = empty_entry(0, name.to_owned(), false, decoded);
    meta.validate()?;
    budget.entry(&meta.name, meta.size)?;
    notify(
        connection,
        Frame::new(Message::Entry {
            entry: meta.clone(),
        }),
    )?;
    notify(connection, Frame::new(Message::ManifestEnd))?;
    let second = ArchiveBudget::new(budget.limits());
    let check = || budget.checkpoint(checkpoint);
    let mut input = BudgetReader {
        reader: ReportedReader::new(
            crate::utils::archive_codec::decoder(codec, source(connection, size))?,
            connection,
        ),
        budget: &second,
        checkpoint: &check,
    };
    notify(connection, Frame::new(Message::Begin { id: 0 }))?;
    let mut writer = HashWriter {
        output: ChunkWriter {
            connection,
            id: 0,
            offset: 0,
        },
        hash: blake3::Hasher::new(),
    };
    if budget.copy(&mut input, &mut writer, checkpoint)? != meta.size
        || writer.hash.finalize() != hash
    {
        return Err(invalid().into());
    }
    notify(connection, Frame::new(Message::End { id: 0 }))?;
    Ok(())
}

struct SeekBudget<'a, R> {
    reader: BudgetReader<'a, R>,
}
impl<R: Read> Read for SeekBudget<'_, R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.reader.read(bytes)
    }
}
impl<R: Seek> Seek for SeekBudget<'_, R> {
    fn seek(&mut self, position: io::SeekFrom) -> io::Result<u64> {
        self.reader
            .budget
            .reader_checkpoint(self.reader.checkpoint)?;
        self.reader.reader.seek(position)
    }
}
fn decode_plain_tar_selection<T: Exchange>(
    connection: &Connection<T>,
    size: u64,
    requested: &std::path::Path,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let mut selection = None;
    let mut archive = tar::Archive::new(SeekBudget {
        reader: BudgetReader {
            reader: Reader::new(connection.clone(), 0, size),
            budget,
            checkpoint,
        },
    });
    for (index, entry) in
        crate::utils::tar_members::members(archive.entries_with_seek()?).enumerate()
    {
        let mut entry = entry?;
        let meta = tar_meta(index as u64, &mut entry)?;
        let chosen = relative_archive_path(&meta.name)? == requested;
        budget.entry(&meta.name, if chosen { meta.size } else { 0 })?;
        notify(
            connection,
            Frame::new(Message::Entry {
                entry: meta.clone(),
            }),
        )?;
        if chosen {
            if selection.is_some() || meta.directory {
                return Err(invalid().into());
            }
            let mut hash = blake3::Hasher::new();
            if io::copy(&mut entry, &mut hash)? != meta.size {
                return Err(invalid().into());
            }
            selection = Some((meta, hash.finalize()));
        }
    }
    let (meta, hash) = selection.ok_or_else(invalid)?;
    notify(connection, Frame::new(Message::ManifestEnd))?;
    let mut archive = tar::Archive::new(SeekBudget {
        reader: BudgetReader {
            reader: Reader::new(connection.clone(), 0, size),
            budget,
            checkpoint,
        },
    });
    for (index, entry) in
        crate::utils::tar_members::members(archive.entries_with_seek()?).enumerate()
    {
        let mut entry = entry?;
        if index as u64 != meta.id {
            continue;
        }
        if tar_meta(index as u64, &mut entry)? != meta {
            return Err(invalid().into());
        }
        notify(connection, Frame::new(Message::Begin { id: meta.id }))?;
        let mut writer = HashWriter {
            output: ChunkWriter {
                connection,
                id: meta.id,
                offset: 0,
            },
            hash: blake3::Hasher::new(),
        };
        if budget.copy(&mut entry, &mut writer, checkpoint)? != meta.size
            || writer.hash.finalize() != hash
        {
            return Err(invalid().into());
        }
        notify(connection, Frame::new(Message::End { id: meta.id }))?;
        return Ok(());
    }
    Err(invalid().into())
}
struct HashWriter<W> {
    output: W,
    hash: blake3::Hasher,
}
impl<W: Write> Write for HashWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.output.write(bytes)?;
        self.hash.update(&bytes[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::archive_io_protocol::Wire;
    use crate::utils::archive_io_state::ExtractionState;
    use std::collections::HashMap;
    use std::io::{Cursor, SeekFrom};
    use std::sync::{Arc, Mutex};

    struct Broker {
        worker: Wire,
        parent: Wire,
        sources: HashMap<u64, Vec<u8>>,
        metadata: Vec<Entry>,
        output: Cursor<Vec<u8>>,
        output_limit: u64,
        state: Option<ExtractionState>,
        extracted: HashMap<u64, Vec<u8>>,
        read_bytes: u64,
        exchanges: u64,
        finished: bool,
    }
    impl Broker {
        fn new() -> Self {
            Self {
                worker: Wire::new([5; 16]),
                parent: Wire::new([5; 16]),
                sources: HashMap::new(),
                metadata: Vec::new(),
                output: Cursor::new(Vec::new()),
                output_limit: 2 * 1024 * 1024,
                state: None,
                extracted: HashMap::new(),
                read_bytes: 0,
                exchanges: 0,
                finished: false,
            }
        }
        fn handle(&mut self, frame: Frame) -> io::Result<Frame> {
            match &frame.message {
                Message::Read {
                    source,
                    offset,
                    length,
                } => {
                    let source_bytes = self.sources.get(source).ok_or_else(invalid)?;
                    let end = offset
                        .checked_add(*length as u64)
                        .filter(|end| *end <= source_bytes.len() as u64)
                        .ok_or_else(invalid)?;
                    self.read_bytes += *length as u64;
                    return Ok(Frame::data(
                        Message::Bytes {
                            source: *source,
                            offset: *offset,
                        },
                        source_bytes[*offset as usize..end as usize].to_vec(),
                    ));
                }
                Message::Write { offset } => {
                    if self.state.is_some()
                        || offset
                            .checked_add(frame.data.len() as u64)
                            .is_none_or(|end| end > self.output_limit)
                    {
                        return Err(invalid());
                    }
                    self.output.seek(SeekFrom::Start(*offset))?;
                    self.output.write_all(&frame.data)?;
                }
                Message::Source { id } => {
                    return Ok(Frame::new(Message::Entry {
                        entry: self.metadata.get(*id as usize).ok_or_else(invalid)?.clone(),
                    }));
                }
                Message::Checkpoint | Message::Flush | Message::Decoded { .. } => {}
                _ => {
                    if let Some(state) = &mut self.state {
                        state.accept(&frame)?;
                        match &frame.message {
                            Message::Begin { id } if !state.entry(*id)?.directory => {
                                self.extracted.insert(*id, Vec::new());
                            }
                            Message::Chunk { id, .. } => {
                                self.extracted
                                    .get_mut(id)
                                    .ok_or_else(invalid)?
                                    .extend_from_slice(&frame.data);
                            }
                            _ => {}
                        }
                    }
                    if frame.message == Message::Finished {
                        self.finished = true;
                    }
                }
            }
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        }
    }
    impl Exchange for Broker {
        fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
            self.exchanges += 1;
            let mut request = Vec::new();
            self.worker.write(&mut request, &frame)?;
            let frame = self.parent.read(&mut request.as_slice())?;
            let reply = self.handle(frame)?;
            let mut bytes = Vec::new();
            self.parent.write(&mut bytes, &reply)?;
            self.worker.read(&mut bytes.as_slice())
        }
    }
    fn limits(bytes: u64) -> Limits {
        Limits {
            entries: 100,
            bytes,
            depth: 64,
            seconds: 120,
            decoded: bytes,
        }
    }
    fn encoded(format: Format, quality: Quality) -> (Vec<u8>, Vec<u8>) {
        let content: Vec<u8> = (0..(MAX_BLOCK + 13))
            .map(|i| ((i * 29 + i / 257) % 256) as u8)
            .collect();
        let mut broker = Broker::new();
        broker.metadata = vec![
            empty_entry(0, "docs".into(), true, 0),
            empty_entry(
                1,
                "docs/école_日本語.txt".into(),
                false,
                content.len() as u64,
            ),
            empty_entry(2, "empty.txt".into(), false, 0),
        ];
        broker.sources.insert(1, content.clone());
        broker.sources.insert(0, Vec::new());
        broker.sources.insert(2, Vec::new());
        let connection = Arc::new(Mutex::new(broker));
        run(
            connection.clone(),
            Operation::Encode {
                format,
                quality,
                entries: 3,
                output_limit: 2 * 1024 * 1024,
                password: None,
                limits: limits(content.len() as u64),
            },
        )
        .unwrap();
        let broker = connection.lock().unwrap();
        assert!(broker.finished);
        (broker.output.get_ref().clone(), content)
    }
    fn decoded(format: Format, bytes: Vec<u8>, selected: Option<&str>, allowance: u64) -> Broker {
        let size = bytes.len() as u64;
        let mut broker = Broker::new();
        broker.sources.insert(0, bytes);
        broker.state = Some(
            ExtractionState::new(
                limits(allowance),
                selected,
                format != Format::Tar
                    && format != Format::TarGz
                    && format != Format::TarXz
                    && format != Format::TarBz2
                    && format != Format::TarZst
                    || selected.is_some(),
            )
            .unwrap(),
        );
        let connection = Arc::new(Mutex::new(broker));
        run(
            connection.clone(),
            Operation::Decode {
                format,
                source_size: size,
                selected: selected.map(str::to_owned),
                stream_name: None,
                volumes: Vec::new(),
                manifest_only: false,
                password: None,
                limits: limits(allowance),
            },
        )
        .unwrap();
        Arc::try_unwrap(connection)
            .ok()
            .unwrap()
            .into_inner()
            .unwrap()
    }

    #[test]
    fn four_encoders_roundtrip_through_framed_streams_at_all_existing_qualities() {
        for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarZst] {
            for quality in [Quality::Fast, Quality::Normal, Quality::Best] {
                let (bytes, content) = encoded(format, quality);
                let result = decoded(format, bytes.clone(), None, content.len() as u64);
                assert!(result.finished);
                assert!(result.state.as_ref().unwrap().finished());
                assert_eq!(result.extracted.len(), 2);
                assert!(result.extracted.values().any(|bytes| *bytes == content));
                assert!(result.extracted.values().any(Vec::is_empty));
                let result = decoded(
                    format,
                    bytes,
                    Some("docs/école_日本語.txt"),
                    content.len() as u64,
                );
                assert_eq!(result.extracted.len(), 1);
                assert_eq!(result.extracted.values().next().unwrap(), &content);
            }
        }
    }

    #[test]
    fn all_tar_compressions_stream_full_and_selected_members() {
        let (tar, content) = encoded(Format::Tar, Quality::Normal);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(&tar).unwrap();
        let mut xz =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        xz.write_all(&tar).unwrap();
        let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
        bz.write_all(&tar).unwrap();
        for (format, bytes) in [
            (Format::TarGz, gzip.finish().unwrap()),
            (Format::TarXz, xz.finish().unwrap()),
            (Format::TarBz2, bz.finish().unwrap()),
        ] {
            let full = decoded(format, bytes.clone(), None, content.len() as u64);
            assert_eq!(full.extracted.len(), 2);
            assert!(full.extracted.values().any(|bytes| *bytes == content));
            let selected = decoded(format, bytes, Some("empty.txt"), content.len() as u64);
            assert_eq!(selected.extracted.len(), 1);
            assert!(selected.extracted.values().all(Vec::is_empty));
        }
    }

    #[test]
    fn iso_uses_the_existing_checked_index_over_a_remote_reader() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("disc.iso");
        super::super::archive::test_iso_image(&path);
        let bytes = std::fs::read(path).unwrap();
        let full = decoded(Format::Iso, bytes.clone(), None, 1024);
        assert!(full.state.as_ref().unwrap().finished());
        assert_eq!(full.extracted.len(), 2);
        let selected = decoded(Format::Iso, bytes, Some("DOCS/README.TXT"), 11);
        assert_eq!(
            selected.extracted.values().collect::<Vec<_>>(),
            vec![&b"ISO content".to_vec()]
        );
    }

    #[test]
    fn plain_tar_selection_skips_neighbor_payloads_on_both_passes() {
        let mut tar = tar::Builder::new(Vec::new());
        for (name, content) in [
            ("large", vec![0; MAX_BLOCK * 2]),
            ("selected", b"safe".to_vec()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, content.as_slice())
                .unwrap();
        }
        let result = decoded(Format::Tar, tar.into_inner().unwrap(), Some("selected"), 4);
        assert!(result.read_bytes < 8 * 1024);
        assert_eq!(result.extracted.values().next().unwrap(), b"safe");
    }

    fn failing_decode(
        format: Format,
        bytes: Vec<u8>,
        selected: Option<&str>,
        allowance: u64,
    ) -> Broker {
        let mut broker = Broker::new();
        let size = bytes.len() as u64;
        broker.sources.insert(0, bytes.clone());
        broker.state = Some(ExtractionState::new(limits(allowance), selected, true).unwrap());
        let connection = Arc::new(Mutex::new(broker));
        assert!(run(
            connection.clone(),
            Operation::Decode {
                format,
                source_size: size,
                selected: selected.map(str::to_owned),
                stream_name: None,
                volumes: Vec::new(),
                manifest_only: false,
                password: None,
                limits: limits(allowance)
            }
        )
        .is_err());
        let broker = Arc::try_unwrap(connection)
            .ok()
            .unwrap()
            .into_inner()
            .unwrap();
        assert!(!broker.finished);
        assert!(!broker.state.as_ref().unwrap().finished());
        assert_eq!(broker.sources[&0], bytes);
        broker
    }

    #[test]
    fn targeted_seven_keeps_block_crc_verification_for_unselected_tail() {
        let folder = tempfile::tempdir().unwrap();
        for corrupt in [false, true] {
            let path = folder.path().join("crc.7z");
            super::super::archive_seven_open::block_crc_fixture_with_method(&path, corrupt, 0);
            let bytes = std::fs::read(path).unwrap();
            if corrupt {
                failing_decode(Format::SevenZip, bytes, Some("selected.txt"), 4);
            } else {
                let result = decoded(Format::SevenZip, bytes, Some("selected.txt"), 4);
                assert_eq!(result.extracted.values().next().unwrap(), b"safe");
                assert_eq!(result.extracted.len(), 1);
            }
        }
    }

    #[test]
    fn unsafe_late_zip_entry_and_truncated_codecs_cannot_finish() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["safe", "../unsafe"] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"safe").unwrap();
        }
        let result = failing_decode(Format::Zip, writer.finish().unwrap().into_inner(), None, 8);
        assert!(result.extracted.is_empty());
        for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarZst] {
            let (mut bytes, _) = encoded(format, Quality::Fast);
            bytes.truncate(10);
            failing_decode(format, bytes, None, MAX_BLOCK as u64);
        }
    }

    #[test]
    fn source_budget_is_enforced_before_any_content_and_root_markers_remain_valid() {
        let (bytes, content) = encoded(Format::Zip, Quality::Fast);
        assert!(
            failing_decode(Format::Zip, bytes, None, content.len() as u64 - 1)
                .extracted
                .is_empty()
        );
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Directory);
        header.set_size(0);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, ".", io::empty()).unwrap();
        let result = decoded(Format::Tar, tar.into_inner().unwrap(), None, 0);
        assert!(result.finished);
        assert!(result.extracted.is_empty());
    }

    #[test]
    fn portable_times_roundtrip_on_both_sides_of_unix_epoch() {
        for nanos in [0, 1, 100, 999_999_999] {
            let duration = Duration::new(123, nanos);
            for time in [
                std::time::UNIX_EPOCH + duration,
                std::time::UNIX_EPOCH - duration,
            ] {
                assert_eq!(
                    Timestamp::from_system(time).unwrap().system().unwrap(),
                    time
                );
            }
        }
    }

    mod passwords;
    mod round_trips;
}
#[cfg(test)]
#[path = "archive_io_codec/tests/large_zip.rs"]
mod large_zip_tests;
