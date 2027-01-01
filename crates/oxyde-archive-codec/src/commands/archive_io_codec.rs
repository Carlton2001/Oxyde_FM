//! Filesystem-free archive codecs. The broker owns every input and output object.
use crate::models::error::ArchivePasswordFailure;
use crate::models::CommandError;
use crate::utils::archive_codec::{password as archive_password, Plain, Stream};
use crate::utils::member_attributes;
use oxyde_archive_protocol::utils::archive_extras::{Extras, MAX_EXTRAS};
use oxyde_archive_protocol::utils::archive_io_protocol::{
    invalid, Entry, Format, Frame, Limits, Message, Operation, Quality, Special, Timestamp,
    MAX_BLOCK,
};
use oxyde_archive_protocol::utils::archive_io_stream::{
    Connection, Exchange, Reader, WindowReader, Writer,
};
use oxyde_archive_protocol::utils::archive_limits::{ArchiveBudget, ArchiveLimits, BudgetReader};
use oxyde_archive_protocol::utils::archive_password::ArchiveSecret;
use oxyde_archive_protocol::utils::archive_security::relative_archive_path;
use std::io::{self, Read, Seek, Write};

fn request<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<Frame> {
    connection.lock().map_err(|_| invalid())?.exchange(frame)
}
pub(super) fn notify<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<()> {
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

mod encode;
mod repeated_names;
mod zip_members;
pub mod zip_time;
use encode::encode;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// A checkpoint is a round trip, where the codecs call for one at each of their steps. Every
/// other frame lets the parent pause or stop as well, so this is only for work without any.
const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(5);

fn paced<T: Exchange>(connection: &Connection<T>) -> impl Fn() -> io::Result<()> + '_ {
    let last = Cell::new(None::<Instant>);
    move || {
        if last
            .get()
            .is_some_and(|last| last.elapsed() < CHECKPOINT_INTERVAL)
        {
            return Ok(());
        }
        notify(connection, Frame::new(Message::Checkpoint))?;
        last.set(Some(Instant::now()));
        Ok(())
    }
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
/// Whether an archive written here may hold it: a TAR gives files other names, and the others
/// keep the links of Windows as they are.
fn storable(special: Option<Special>, tar: bool) -> bool {
    match special {
        None | Some(Special::SymbolicLink) => true,
        Some(Special::HardLink) => tar,
        Some(Special::WindowsLink) => !tar,
        Some(_) => false,
    }
}

/// None for a member that the archive goes without.
fn metadata<T: Exchange>(
    connection: &Connection<T>,
    id: u64,
    tar: bool,
) -> io::Result<Option<Entry>> {
    let frame = request(connection, Frame::new(Message::Source { id }))?;
    let entry = match frame.message {
        Message::Entry { entry } => entry,
        Message::Absent { id: absent } if absent == id && frame.data.is_empty() => return Ok(None),
        _ => return Err(invalid()),
    };
    if entry.id != id || !frame.data.is_empty() || !storable(entry.special, tar) {
        return Err(invalid());
    }
    entry.validate()?;
    Ok(Some(entry))
}

pub fn run<T: Exchange + Send + 'static>(
    connection: Connection<T>,
    operation: Operation,
) -> Result<(), CommandError> {
    let limits = match &operation {
        Operation::Decode { limits, .. } | Operation::Encode { limits, .. } => *limits,
    };
    let pauses = connection.lock().map_err(|_| invalid())?.pauses();
    let budget = ArchiveBudget::with_pauses(archive_limits(limits)?, pauses.clone());
    let checkpoint = paced(&connection);
    match operation {
        Operation::Encode {
            format,
            quality,
            entries,
            output_limit,
            memory,
            password,
            comment,
            ..
        } => {
            // Codec finish/MT backpressure can spend seconds computing without an
            // I/O request. Keep the control conversation alive during that work.
            std::thread::scope(|scope| -> Result<(), CommandError> {
                let encoder_connection = connection.clone();
                let handle = scope.spawn(move || {
                    let budget = ArchiveBudget::with_pauses(archive_limits(limits)?, pauses);
                    let checkpoint = paced(&encoder_connection);
                    encode(
                        &encoder_connection,
                        format,
                        quality,
                        entries,
                        output_limit,
                        memory,
                        password.as_ref(),
                        comment,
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
            repeats,
            last_names,
            skips,
            extras,
            ..
        } => {
            decode(
                &connection,
                format,
                source_size,
                if repeats {
                    Wanted::EveryName
                } else if last_names && selected.is_none() {
                    Wanted::LastNames
                } else {
                    selected.as_deref().map_or(Wanted::All, Wanted::Only)
                },
                skips,
                if extras { MAX_EXTRAS } else { 0 },
                password.as_ref(),
                &budget,
                &checkpoint,
            )?;
        }
    }
    notify(&connection, Frame::new(Message::Finished))?;
    Ok(())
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
        special: None,
        mode: 0,
        extras: None,
    }
}
/// A link whose target is not usable and a device have no content for the parent, whatever
/// the archive stores for them. A linked folder is a link.
fn set_special(meta: &mut Entry, special: Option<Special>) {
    meta.special = special;
    meta.directory &= special.is_none();
    if !has_content(meta) {
        meta.size = 0;
    }
}
fn has_content(meta: &Entry) -> bool {
    !matches!(
        meta.special,
        Some(Special::UnreadableLink | Special::Device)
    )
}
/// Sends content by blocks of `MAX_BLOCK`: decoders give far less at a time, and the parent
/// has one write to do for each block, with a proof on the disk before it for an opened file.
struct ChunkWriter<'a, T> {
    connection: &'a Connection<T>,
    id: u64,
    offset: u64,
    pending: Vec<u8>,
}
impl<'a, T: Exchange> ChunkWriter<'a, T> {
    fn new(connection: &'a Connection<T>, id: u64) -> Self {
        Self {
            connection,
            id,
            offset: 0,
            pending: Vec::new(),
        }
    }
    fn send(&mut self) -> io::Result<()> {
        // A small file has no use for a whole block.
        let next = if self.pending.len() == MAX_BLOCK {
            MAX_BLOCK
        } else {
            0
        };
        let bytes = std::mem::replace(&mut self.pending, Vec::with_capacity(next));
        let count = bytes.len() as u64;
        let (id, offset) = (self.id, self.offset);
        notify(
            self.connection,
            Frame::data(Message::Chunk { id, offset }, bytes),
        )?;
        self.offset = self.offset.checked_add(count).ok_or_else(invalid)?;
        Ok(())
    }
    /// Sends what is left: nothing does it when the content is refused.
    fn finish(mut self, budget: &ArchiveBudget) -> io::Result<()> {
        if !self.pending.is_empty() {
            self.send()?;
        }
        budget.check_time()
    }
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
    /// What was read failed, and not what was reported.
    damaged: bool,
    /// Its end was met.
    ended: bool,
}
impl<'a, R, T> ReportedReader<'a, R, T> {
    fn new(reader: R, connection: &'a Connection<T>) -> Self {
        Self {
            reader,
            connection,
            pending: 0,
            damaged: false,
            ended: false,
        }
    }
}
impl<R: Read, T: Exchange> Read for ReportedReader<'_, R, T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(bytes);
        self.damaged = read.is_err();
        let count = read?;
        self.ended |= count == 0 && !bytes.is_empty();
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
        let count = bytes.len().min(MAX_BLOCK - self.pending.len());
        self.pending.extend_from_slice(&bytes[..count]);
        if self.pending.len() == MAX_BLOCK {
            self.send()?;
        }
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
    if !entry.directory && has_content(entry) {
        let mut writer = ChunkWriter::new(connection, entry.id);
        if budget.copy(input, &mut writer, checkpoint)? != entry.size {
            return Err(invalid());
        }
        writer.finish(budget)?;
    }
    notify(connection, Frame::new(Message::End { id: entry.id }))
}

/// What the parent decodes an archive for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted<'a> {
    All,
    /// The last member of each name, of a TAR known to give some twice.
    LastNames,
    /// Every member, to rebuild the archive: a name given twice is announced twice.
    EveryName,
    Only(&'a str),
}

#[allow(clippy::too_many_arguments)]
fn decode<T: Exchange + Send + 'static>(
    connection: &Connection<T>,
    format: Format,
    size: u64,
    wanted: Wanted<'_>,
    skips: bool,
    extras: usize,
    password: Option<&ArchiveSecret>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    let requested = match wanted {
        Wanted::Only(selected) => Some(relative_archive_path(selected)?),
        _ => None,
    };
    match format {
        Format::Zip => {
            let mut archive = zip_members::read_archive(Box::new(source(connection, size)))?;
            budget.check_entry_count(archive.len())?;
            let mut members = Vec::with_capacity(archive.len());
            let mut left = extras;
            for index in 0..archive.len() {
                budget.checkpoint(checkpoint)?;
                members.push(zip_members::described(&mut archive, index, &mut left)?);
            }
            zip_members::keep_real_folders(&mut members);
            if wanted == Wanted::EveryName && archive.has_duplicate_names() {
                let repeated = zip_members::repeated(archive, &members)?;
                for id in 0..2 {
                    let entry = Entry {
                        id,
                        ..repeated.clone()
                    };
                    notify(connection, Frame::new(Message::Entry { entry }))?;
                }
                return Err(invalid().into());
            }
            let mut selection = None;
            for (index, meta) in members.into_iter().enumerate() {
                budget.checkpoint(checkpoint)?;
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
            if extras != 0 && !archive.comment().is_empty() {
                let comment = archive.comment().to_vec();
                notify(connection, Frame::data(Message::Comment, comment))?;
            }
            notify(connection, Frame::new(Message::ManifestEnd))?;
            zip_members::send(
                connection,
                &mut archive,
                selection,
                skips,
                password,
                budget,
                checkpoint,
            )?;
        }
        Format::SevenZip => decode_seven(
            connection,
            size,
            (requested.as_deref(), wanted == Wanted::EveryName, extras),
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
                (requested.as_deref(), wanted == Wanted::LastNames, extras),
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

fn seven_meta(
    id: u64,
    entry: &sevenz_rust2::ArchiveEntry,
    extras: &mut usize,
) -> io::Result<Entry> {
    let mut meta = empty_entry(id, entry.name().into(), entry.is_directory(), entry.size());
    set_special(&mut meta, super::archive_seven_open::special(entry)?);
    meta.mode = super::archive_seven_open::permissions(entry);
    if *extras != 0 && entry.has_windows_attributes {
        let usual = member_attributes::usual(entry.is_directory());
        meta.extras = Extras::of_windows(entry.windows_attributes, usual, "").told(extras);
    }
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
    (requested, every_name, mut extras): (Option<&std::path::Path>, bool, usize),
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
    let mut input = source(connection, size);
    let archive = sevenz_rust2::Archive::read(&mut input, &password).map_err(archive_error)?;
    budget.check_entry_count(archive.files.len())?;
    let members = archive.files.iter().enumerate();
    let mut members = members
        .map(|(index, entry)| seven_meta(index as u64, entry, &mut extras))
        .collect::<io::Result<Vec<_>>>()?;
    member_attributes::keep_real_folders(&mut members, |index| archive.files[index].is_directory());
    let sent = if every_name {
        members.into_iter().map(Some).collect()
    } else {
        repeated_names::last_of_each(members.into_iter().map(|meta| (meta, None)))?
    };
    let mut selected = None;
    for (index, (entry, meta)) in archive.files.iter().zip(&sent).enumerate() {
        let Some(meta) = meta else {
            continue;
        };
        budget.checkpoint(checkpoint)?;
        let chosen = requested.is_none_or(|requested| {
            relative_archive_path(entry.name()).is_ok_and(|path| path == requested)
        });
        budget.entry(entry.name(), if chosen { meta.size } else { 0 })?;
        if requested.is_some() && chosen {
            if selected.is_some() || meta.directory {
                return Err(invalid().into());
            }
            selected = Some((index, meta));
        }
        notify(
            connection,
            Frame::new(Message::Entry {
                entry: meta.clone(),
            }),
        )?;
    }
    if requested.is_some() && selected.is_none() {
        return Err(invalid().into());
    }
    notify(connection, Frame::new(Message::ManifestEnd))?;
    if let Some((index, meta)) = selected {
        let entry = &archive.files[index];
        if !entry.has_stream {
            if entry.size() != 0 {
                return Err(invalid().into());
            }
            copy_entry(
                connection,
                &meta.clone(),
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
            sevenz_rust2::BlockDecoder::new(1, block, &archive, &password, &mut input)
                .for_each_entries(&mut |candidate, input| {
                    let mut input = BudgetReader {
                        reader: ReportedReader::new(input, connection),
                        budget,
                        checkpoint,
                    };
                    if std::ptr::eq(candidate, entry) {
                        copy_entry(connection, &meta.clone(), &mut input, budget, checkpoint)?;
                        // The next member starts after what this one stores, sent or not.
                        io::copy(&mut input, &mut io::sink())?;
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
        let mut seven = sevenz_rust2::ArchiveReader::new(source(connection, size), password)
            .map_err(archive_error)?;
        seven.set_thread_count(1);
        // A name does not tell a member from another of the same: its place does.
        let first = seven.archive().files.as_ptr().addr();
        seven
            .for_each_entries(|entry, input| {
                let place = std::ptr::from_ref(entry).addr() - first;
                let index = place / size_of::<sevenz_rust2::ArchiveEntry>();
                let meta = sent.get(index).ok_or_else(invalid)?.as_ref();
                if let Some(meta) = meta {
                    copy_entry(connection, meta, input, budget, checkpoint)?;
                }
                if meta.is_none_or(|meta| !has_content(meta)) {
                    // The next member starts after what this one stores.
                    let mut input = BudgetReader {
                        reader: ReportedReader::new(input, connection),
                        budget,
                        checkpoint,
                    };
                    io::copy(&mut input, &mut io::sink())?;
                }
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
) -> io::Result<Box<dyn Stream>> {
    let source = source(connection, size);
    match format.tar_codec() {
        Some(codec) => crate::utils::archive_codec::decoder(codec, source),
        None if format == Format::Tar => Ok(Box::new(Plain::new(source))),
        None => Err(invalid()),
    }
}
/// A TAR ends before its compressed stream, whose checksum comes last: reads what is left of
/// it, and nothing of what follows. False when it is damaged or cut there, past the last member.
fn check_stream<T: Exchange>(
    archive: tar::Archive<BudgetReader<'_, ReportedReader<'_, Box<dyn Stream>, T>>>,
) -> io::Result<bool> {
    let mut left = archive.into_inner();
    // Without the zeros that end a TAR, nothing tells its last member from one before a cut.
    let endless = left.reader.ended;
    left.reader.reader.end_with_member();
    let mut padding = Padding { only: true };
    match io::copy(&mut left, &mut padding) {
        Ok(_) => Ok(true),
        // Anything but those zeros may be members the damage hides.
        Err(_) if left.reader.damaged && padding.only && !endless => Ok(false),
        Err(error) => Err(error),
    }
}
struct Padding {
    only: bool,
}
impl Write for Padding {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.only &= bytes.iter().all(|byte| *byte == 0);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
/// A member and the target of a link, sent as its content.
struct TarMember {
    meta: Entry,
    target: Option<Vec<u8>>,
}
impl TarMember {
    /// Without its content: what it is called, and what it is another name of.
    fn named(self) -> (Entry, Option<Vec<u8>>) {
        let hard = self.meta.special == Some(Special::HardLink);
        (self.meta, self.target.filter(|_| hard))
    }
    /// The hash of its content, whole.
    fn hash(&self, entry: &mut impl Read) -> io::Result<blake3::Hash> {
        let mut hash = blake3::Hasher::new();
        if io::copy(&mut self.content(entry), &mut hash)? != self.meta.size {
            return Err(invalid());
        }
        Ok(hash.finalize())
    }
    fn content<'a>(&'a self, entry: &'a mut impl Read) -> Box<dyn Read + 'a> {
        match &self.target {
            Some(target) => Box::new(target.as_slice()),
            None => Box::new(entry),
        }
    }
}
fn tar_member<R: Read>(
    id: u64,
    entry: &mut tar::Entry<'_, R>,
    extras: &mut usize,
) -> io::Result<TarMember> {
    use crate::utils::tar_members::{member, Member};
    let (directory, special) = match member(entry)? {
        Member::Directory => (true, None),
        Member::File => (false, None),
        Member::Special(special, target) => (false, Some((special, target))),
    };
    let name = entry.path()?.to_str().ok_or_else(invalid)?.to_owned();
    let mut meta = empty_entry(id, name, directory, entry.size());
    if let Some((special, target)) = &special {
        meta.special = Some(*special);
        meta.size = target.len() as u64;
    }
    meta.mode = entry.header().mode()? & 0o7777;
    meta.modified = entry
        .header()
        .mtime()
        .ok()
        .and_then(|seconds| seconds.try_into().ok())
        .map(|seconds| Timestamp { seconds, nanos: 0 });
    if *extras != 0 {
        let header = *entry.header().as_bytes();
        let records = entry.pax_extensions()?.into_iter().flatten().flatten();
        let records = records.map(|record| (record.key_bytes(), record.value_bytes()));
        meta.extras = Extras::of_tar(&header, records).told(extras);
    }
    meta.validate()?;
    Ok(TarMember {
        meta,
        target: special.map(|(_, target)| target),
    })
}

fn decode_tar<T: Exchange + 'static>(
    connection: &Connection<T>,
    format: Format,
    size: u64,
    (requested, last_names, extras): (Option<&std::path::Path>, bool, usize),
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    if let Some(requested) = requested.filter(|_| format == Format::Tar) {
        return decode_plain_tar_selection(connection, size, requested, budget, checkpoint);
    }
    // A selected TAR uses a complete first pass, then reads only that member on
    // a fresh source cursor. The hash ties the two traversals to the selected data.
    let mut selection = None;
    let mut members = Vec::new();
    let mut sent = None;
    let mut verified = true;
    let renewed = budget.renewed();
    let budget = if last_names {
        let mut archive = tar::Archive::new(BudgetReader {
            reader: ReportedReader::new(tar_reader(connection, format, size)?, connection),
            budget,
            checkpoint,
        });
        let mut left = extras;
        for (index, entry) in crate::utils::tar_members::members(archive.entries()?).enumerate() {
            let member = tar_member(index as u64, &mut entry?, &mut left)?;
            budget.entry(&member.meta.name, member.meta.size)?;
            members.push(member.named());
        }
        verified &= check_stream(archive)?;
        sent = Some(repeated_names::last_of_each(members.drain(..))?);
        &renewed
    } else {
        budget
    };
    let mut archive = tar::Archive::new(BudgetReader {
        reader: ReportedReader::new(tar_reader(connection, format, size)?, connection),
        budget,
        checkpoint,
    });
    let mut left = extras;
    for (index, entry) in crate::utils::tar_members::members(archive.entries()?).enumerate() {
        let mut entry = entry?;
        let mut member = tar_member(index as u64, &mut entry, &mut left)?;
        if let Some(sent) = &sent {
            let Some(last) = sent.get(index).ok_or_else(invalid)? else {
                continue;
            };
            member.meta.id = last.id;
            if member.meta != *last {
                return Err(invalid().into());
            }
        }
        let meta = &member.meta;
        let chosen = requested.is_none_or(|requested| {
            relative_archive_path(&meta.name).is_ok_and(|path| path == requested)
        });
        budget.entry(&meta.name, if chosen { meta.size } else { 0 })?;
        if requested.is_none() {
            notify(
                connection,
                Frame::new(Message::Entry {
                    entry: meta.clone(),
                }),
            )?;
            let mut content = member.content(&mut entry);
            copy_entry(connection, meta, &mut content, budget, checkpoint)?;
            continue;
        }
        if chosen {
            selection = Some((meta.clone(), member.hash(&mut entry)?));
        }
        members.push(member.named());
    }
    verified &= check_stream(archive)?;
    let sent = repeated_names::announce_last(connection, members)?;
    if requested.is_some() {
        let (meta, hash) = selection.ok_or_else(invalid)?;
        let id = sent.get(meta.id as usize).copied().flatten();
        let id = id.filter(|_| !meta.directory).ok_or_else(invalid)?;
        let second = budget.renewed();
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
            let member = tar_member(index as u64, &mut entry, &mut 0)?;
            if member.meta != meta {
                return Err(invalid().into());
            }
            notify(connection, Frame::new(Message::Begin { id }))?;
            let mut hash_writer = HashWriter {
                output: ChunkWriter::new(connection, id),
                hash: blake3::Hasher::new(),
            };
            if budget.copy(
                &mut member.content(&mut entry),
                &mut hash_writer,
                checkpoint,
            )? != meta.size
                || hash_writer.hash.finalize() != hash
            {
                return Err(invalid().into());
            }
            hash_writer.output.finish(budget)?;
            notify(connection, Frame::new(Message::End { id }))?;
            found = true;
            break;
        }
        if !found {
            return Err(invalid().into());
        }
    }
    if !verified {
        notify(connection, Frame::new(Message::Unverified))?;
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
    let second = budget.renewed();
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
        output: ChunkWriter::new(connection, 0),
        hash: blake3::Hasher::new(),
    };
    if budget.copy(&mut input, &mut writer, checkpoint)? != meta.size
        || writer.hash.finalize() != hash
    {
        return Err(invalid().into());
    }
    writer.output.finish(budget)?;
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
    let mut members = Vec::new();
    let mut archive = tar::Archive::new(SeekBudget {
        reader: BudgetReader {
            reader: source(connection, size),
            budget,
            checkpoint,
        },
    });
    for (index, entry) in
        crate::utils::tar_members::members(archive.entries_with_seek()?).enumerate()
    {
        let mut entry = entry?;
        let member = tar_member(index as u64, &mut entry, &mut 0)?;
        let meta = &member.meta;
        let chosen = relative_archive_path(&meta.name)? == requested;
        budget.entry(&meta.name, if chosen { meta.size } else { 0 })?;
        if chosen {
            selection = Some((meta.clone(), member.hash(&mut entry)?));
        }
        members.push(member.named());
    }
    let (meta, hash) = selection.ok_or_else(invalid)?;
    let sent = repeated_names::announce_last(connection, members)?;
    let id = sent.get(meta.id as usize).copied().flatten();
    let id = id.filter(|_| !meta.directory).ok_or_else(invalid)?;
    let mut archive = tar::Archive::new(SeekBudget {
        reader: BudgetReader {
            reader: source(connection, size),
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
        let member = tar_member(index as u64, &mut entry, &mut 0)?;
        if member.meta != meta {
            return Err(invalid().into());
        }
        notify(connection, Frame::new(Message::Begin { id }))?;
        let mut writer = HashWriter {
            output: ChunkWriter::new(connection, id),
            hash: blake3::Hasher::new(),
        };
        if budget.copy(&mut member.content(&mut entry), &mut writer, checkpoint)? != meta.size
            || writer.hash.finalize() != hash
        {
            return Err(invalid().into());
        }
        writer.output.finish(budget)?;
        notify(connection, Frame::new(Message::End { id }))?;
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
#[path = "../../../oxyde-integration-tests/tests/support/archive_broker.rs"]
mod broker;

#[cfg(test)]
mod tests {
    use super::broker::*;
    use super::*;
    use oxyde_archive_protocol::utils::archive_io_state::ExtractionState;
    use std::{
        io::Cursor,
        sync::{Arc, Mutex},
    };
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
                memory: oxyde_archive_protocol::utils::archive_io_protocol::encode_memory(format),
                password: None,
                comment: Vec::new(),
                limits: limits(content.len() as u64),
            },
        )
        .unwrap();
        let broker = connection.lock().unwrap();
        assert!(broker.finished);
        (broker.output.get_ref().clone(), content)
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
        // The first window after each jump.
        assert!(result.read_bytes < 16 * 1024);
        assert_eq!(result.extracted.values().next().unwrap(), b"safe");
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

    mod checksums;
    mod output_limit;
    mod round_trips;
    mod solid_blocks;
    mod traffic;
}
