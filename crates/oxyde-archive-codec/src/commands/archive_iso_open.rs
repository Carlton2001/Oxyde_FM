//! Bounded ISO indexing shared by navigation, search and extraction.
use crate::models::{file_entry::FileEntry, CommandError};
use chrono::{FixedOffset, TimeZone};
use oxyde_archive_protocol::utils::archive_io_protocol::{Special, Timestamp};
use oxyde_archive_protocol::utils::archive_limits::{ArchiveBudget, ArchiveLimits, BudgetReader};
use oxyde_archive_protocol::utils::archive_links::{self, target_text};
use oxyde_archive_protocol::utils::archive_security::relative_archive_path;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[path = "archive_iso_open/rock_ridge.rs"]
mod rock_ridge;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

struct Image<'a, R = File> {
    file: R,
    length: u64,
    budget: &'a ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
}

impl<R: Read + Seek> Image<'_, R> {
    fn check_range(&self, offset: u64, length: u64) -> io::Result<()> {
        if offset
            .checked_add(length)
            .is_none_or(|end| end > self.length)
        {
            return Err(invalid("Truncated ISO extent"));
        }
        Ok(())
    }

    fn read_at(&mut self, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
        self.budget.checkpoint(self.checkpoint)?;
        self.check_range(offset, bytes.len() as u64)?;
        self.file.seek(SeekFrom::Start(offset))?;
        BudgetReader {
            reader: &mut self.file,
            budget: self.budget,
            checkpoint: self.checkpoint,
        }
        .read_exact(bytes)
    }
}

#[derive(Clone, Copy)]
struct Extent {
    offset: u64,
    length: u64,
}

struct Record {
    raw_name: Vec<u8>,
    extent: Extent,
    modified: Option<Timestamp>,
    directory: bool,
    final_extent: bool,
    /// After the identifier and its padding: Rock Ridge's entries.
    system_use: Vec<u8>,
}

struct Entry {
    path: PathBuf,
    directory: bool,
    modified: Option<Timestamp>,
    extents: Vec<Extent>,
    /// A link and its target, or a device.
    special: Option<(Special, Vec<u8>)>,
    /// The permissions, when Rock Ridge gives them.
    mode: Option<u32>,
}

/// What Rock Ridge says of a record that is not a folder.
fn special(fields: &rock_ridge::Fields) -> Option<(Special, Vec<u8>)> {
    if let Some(target) = &fields.target {
        return Some(match target_text(target) {
            Some(_) => (Special::SymbolicLink, target.clone()),
            None => (Special::UnreadableLink, Vec::new()),
        });
    }
    match fields.mode? & 0o170000 {
        0 | 0o100000 => None,
        0o120000 => Some((Special::UnreadableLink, Vec::new())),
        _ => Some((Special::Device, Vec::new())),
    }
}

impl Entry {
    fn size(&self) -> io::Result<u64> {
        if let Some((_, target)) = &self.special {
            return Ok(target.len() as u64);
        }
        self.extents.iter().try_fold(0u64, |size, extent| {
            size.checked_add(extent.length)
                .ok_or_else(|| invalid("Invalid ISO file size"))
        })
    }

    fn file_entry(&self, archive: &std::sync::Arc<PathBuf>) -> io::Result<FileEntry> {
        Ok(FileEntry {
            archive_path: Some(archive.clone()),
            name: self
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            path: archive.join(&self.path).to_string_lossy().into_owned(),
            is_dir: self.directory,
            size: self.size()?,
            modified: self
                .modified
                .and_then(|time| u64::try_from(time.seconds).ok())
                .map(|seconds| seconds * 1000)
                .unwrap_or_default(),
            archive_member: self
                .special
                .as_ref()
                .map(|(kind, target)| archive_links::listed(*kind, Some(target))),
            ..FileEntry::default()
        })
    }
}

fn both_u32(bytes: &[u8]) -> io::Result<u32> {
    let little = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    if little != u32::from_be_bytes(bytes[4..8].try_into().unwrap()) {
        return Err(invalid("Inconsistent ISO extent metadata"));
    }
    Ok(little)
}

/// The date of a record: years since 1900, then the local time and how many quarters of an
/// hour it is ahead of UTC. None when it holds no valid one.
fn recorded(date: &[u8]) -> Option<Timestamp> {
    let [year, month, day, hour, minute, second] =
        std::array::from_fn(|index| u32::from(date[index]));
    let ahead = FixedOffset::east_opt(i32::from(date[6] as i8) * 15 * 60)?;
    let time = ahead
        .with_ymd_and_hms(1900 + year as i32, month, day, hour, minute, second)
        .single()?;
    Some(Timestamp {
        seconds: time.timestamp(),
        nanos: 0,
    })
}

fn record(bytes: &[u8], block_size: u64) -> io::Result<Record> {
    if bytes.len() < 34 || bytes[0] as usize != bytes.len() {
        return Err(invalid("Invalid ISO directory record length"));
    }
    let name_length = bytes[32] as usize;
    if name_length == 0 || 33 + name_length > bytes.len() {
        return Err(invalid("Invalid ISO file identifier length"));
    }
    if bytes[26] != 0 || bytes[27] != 0 || bytes[28..32] != [1, 0, 0, 1] {
        return Err(invalid(
            "Interleaved or multi-volume ISO files are not supported",
        ));
    }
    let location = both_u32(&bytes[2..10])? as u64;
    let length = both_u32(&bytes[10..18])? as u64;
    // The extended-attribute blocks precede the actual content.
    let offset = (location + bytes[1] as u64)
        .checked_mul(block_size)
        .ok_or_else(|| invalid("Invalid ISO extent offset"))?;
    // An identifier of even length is followed by one padding byte.
    let system_use = 33 + name_length + (1 - name_length % 2);
    Ok(Record {
        raw_name: bytes[33..33 + name_length].to_vec(),
        extent: Extent { offset, length },
        modified: recorded(&bytes[18..25]),
        directory: bytes[25] & 2 != 0,
        final_extent: bytes[25] & 128 == 0,
        system_use: bytes.get(system_use..).unwrap_or_default().to_vec(),
    })
}

/// Most descriptors probed after the primary one while looking for UDF.
const MAX_PROBED_DESCRIPTORS: u64 = 64;

/// A UDF descriptor follows the ISO 9660 set. A UDF bridge, such as a Windows
/// installation image, may keep only a placeholder ISO 9660 tree: the system
/// mounts the image instead.
fn has_udf<R: Read + Seek>(image: &mut Image<'_, R>, primary: u64) -> bool {
    let mut extended = false;
    for index in 1..=MAX_PROBED_DESCRIPTORS {
        let mut descriptor = [0u8; 7];
        let offset = primary + index * 2048;
        // A few bytes, bounded by the count above: outside the decoded budget.
        let read = image.check_range(offset, 7).and_then(|()| {
            image.file.seek(SeekFrom::Start(offset))?;
            image.file.read_exact(&mut descriptor)
        });
        if read.is_err() {
            return false;
        }
        if !extended {
            if &descriptor[1..7] != b"CD001\x01" {
                return false;
            }
            extended = descriptor[0] == 255;
            continue;
        }
        match &descriptor[1..6] {
            b"NSR02" | b"NSR03" => return true,
            b"BEA01" | b"BOOT2" | b"CDW02" => {}
            // TEA01 ends the extended area; anything else is not part of it.
            _ => return false,
        }
    }
    false
}

/// Directory records never cross a 2048-byte logical sector, whatever the
/// logical block size of the extents.
const SECTOR: u64 = 2048;

/// The tree to read and where its names come from: Rock Ridge's in the primary tree,
/// else the Joliet tree's Unicode ones, else the ISO 9660 identifiers.
struct Tree {
    block_size: u64,
    root: Record,
    names: Names,
}

#[derive(Clone, Copy)]
enum Names {
    Iso,
    Joliet,
    /// The bytes skipped before each record's system use area.
    RockRidge {
        skip: usize,
    },
}

fn volume_root(descriptor: &[u8; 2048]) -> io::Result<(u64, Record)> {
    let block_size = u16::from_le_bytes(descriptor[128..130].try_into().unwrap()) as u64;
    if block_size != u16::from_be_bytes(descriptor[130..132].try_into().unwrap()) as u64
        || !(512..=SECTOR).contains(&block_size)
        || !block_size.is_power_of_two()
    {
        return Err(invalid("Invalid ISO logical block size"));
    }
    let root = record(&descriptor[156..190], block_size)?;
    if !root.directory || !root.final_extent || root.raw_name != [0] {
        return Err(invalid("Invalid ISO root directory"));
    }
    Ok((block_size, root))
}

/// A supplementary descriptor with one of the UCS-2 escape sequences (levels 1 to 3).
fn is_joliet(descriptor: &[u8; 2048]) -> bool {
    descriptor[6] == 1 && matches!(&descriptor[88..91], b"%/@" | b"%/C" | b"%/E")
}

fn root_record<R: Read + Seek>(image: &mut Image<'_, R>) -> io::Result<Tree> {
    let mut offset = 16 * SECTOR;
    let mut primary = None;
    let mut joliet = None;
    for _ in 0..=MAX_PROBED_DESCRIPTORS {
        // Past the primary descriptor, the set only adds an optional Joliet tree:
        // a truncated or damaged rest keeps the primary tree readable.
        if primary.is_some() && image.check_range(offset, SECTOR).is_err() {
            break;
        }
        let mut descriptor = [0u8; 2048];
        if primary.is_none() {
            image.read_at(offset, &mut descriptor)?;
        } else {
            // Bounded by the count above, like `has_udf`: outside the decoded budget.
            image.budget.checkpoint(image.checkpoint)?;
            image.file.seek(SeekFrom::Start(offset))?;
            image.file.read_exact(&mut descriptor)?;
        }
        if &descriptor[1..6] != b"CD001" {
            if primary.is_some() {
                break;
            }
            return Err(invalid("Invalid ISO volume descriptor"));
        }
        match descriptor[0] {
            1 if primary.is_none() => {
                if descriptor[6] != 1 {
                    return Err(invalid("Invalid ISO volume descriptor"));
                }
                primary = Some(volume_root(&descriptor)?);
                if has_udf(image, offset) {
                    return Err(invalid("UDF disc images are mounted, not read as ISO 9660"));
                }
            }
            // A damaged Joliet tree leaves the primary one readable.
            2 if joliet.is_none() && is_joliet(&descriptor) => {
                joliet = volume_root(&descriptor).ok()
            }
            255 => break,
            _ => {}
        }
        offset += SECTOR;
    }
    let (block_size, root) =
        primary.ok_or_else(|| invalid("Missing ISO primary volume descriptor"))?;
    if let Some(skip) = rock_ridge::detect(image, &root, block_size) {
        return Ok(Tree {
            block_size,
            root,
            names: Names::RockRidge { skip },
        });
    }
    Ok(match joliet {
        Some((block_size, root)) => Tree {
            block_size,
            root,
            names: Names::Joliet,
        },
        None => Tree {
            block_size,
            root,
            names: Names::Iso,
        },
    })
}

/// Joliet identifiers are big-endian UCS-2; ISO 9660 ones are ASCII.
fn identifier(raw: &[u8], joliet: bool) -> io::Result<String> {
    let encoding = || invalid("Invalid ISO file identifier encoding");
    if !joliet {
        return std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| encoding());
    }
    if !raw.len().is_multiple_of(2) {
        return Err(encoding());
    }
    char::decode_utf16(
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair)),
    )
    .collect::<Result<String, _>>()
    .map_err(|_| encoding())
}

fn index<R: Read + Seek>(image: &mut Image<'_, R>) -> Result<Vec<Entry>, CommandError> {
    let Tree {
        block_size,
        root,
        names,
    } = root_record(image)?;
    let mut directories = vec![(PathBuf::new(), root.extent)];
    let mut visited = HashSet::new();
    let mut paths = HashSet::new();
    let mut entries: Vec<Entry> = Vec::new();
    while let Some((parent, directory)) = directories.pop() {
        image.budget.checkpoint(image.checkpoint)?;
        image.check_range(directory.offset, directory.length)?;
        if !visited.insert((directory.offset, directory.length)) {
            return Err(invalid("Cyclic or aliased ISO directory").into());
        }
        let end = directory.offset + directory.length;
        let mut position = directory.offset;
        let mut continuation: Option<(Vec<u8>, usize)> = None;
        while position < end {
            let mut bytes = [0u8; 255];
            image.read_at(position, &mut bytes[..1])?;
            let length = bytes[0] as usize;
            if length == 0 {
                let next = (position / SECTOR + 1) * SECTOR;
                // ISO records cannot continue past zero padding in this block.
                while position < next.min(end) {
                    let count = ((next.min(end) - position) as usize).min(bytes.len());
                    image.read_at(position, &mut bytes[..count])?;
                    if bytes[..count].iter().any(|byte| *byte != 0) {
                        return Err(invalid("Invalid ISO directory padding").into());
                    }
                    position += count as u64;
                }
                continue;
            }
            if length < 34
                || position + length as u64 > end
                || position % SECTOR + length as u64 > SECTOR
            {
                return Err(invalid("Invalid ISO directory record bounds").into());
            }
            image.read_at(position + 1, &mut bytes[1..length])?;
            position += length as u64;
            let mut entry = record(&bytes[..length], block_size)?;
            if entry.raw_name == [0] || entry.raw_name == [1] {
                if !entry.directory || continuation.is_some() {
                    return Err(invalid("Invalid ISO special directory record").into());
                }
                continue;
            }
            let mut rock_ridge_name = None;
            let mut special = None;
            let mut mode = None;
            if let Names::RockRidge { skip } = names {
                let fields = rock_ridge::fields(image, &entry, skip, block_size)?;
                if fields.relocated {
                    // Listed where the placeholder that points to it stands.
                    if !entry.directory || continuation.is_some() {
                        return Err(invalid("Invalid Rock Ridge relocated directory").into());
                    }
                    continue;
                }
                if let Some(block) = fields.child {
                    if entry.directory || !entry.final_extent || continuation.is_some() {
                        return Err(invalid("Invalid Rock Ridge child link").into());
                    }
                    entry.extent = rock_ridge::child_extent(image, block, block_size)?;
                    entry.directory = true;
                }
                if !entry.directory {
                    special = self::special(&fields);
                }
                mode = fields.mode;
                rock_ridge_name = fields.name;
            }
            // A Rock Ridge name is the file's own; an identifier loses its version and the
            // dot of an empty extension, as the existing ISO listing shows it.
            let display = match rock_ridge_name {
                Some(name) => name,
                None => {
                    let identifier = identifier(&entry.raw_name, matches!(names, Names::Joliet))?;
                    let display = identifier.split(';').next().unwrap_or("");
                    display.strip_suffix('.').unwrap_or(display).to_owned()
                }
            };
            let display = display.as_str();
            safe_iso_component(display)?;
            let path = parent.join(display);
            let relative = path
                .to_str()
                .ok_or_else(|| invalid("Invalid ISO entry encoding"))?;
            image.budget.entry(relative, 0)?;
            image.check_range(entry.extent.offset, entry.extent.length)?;
            if let Some((previous, _)) = &continuation {
                if previous != &entry.raw_name || entry.directory {
                    return Err(invalid("Invalid ISO multi-extent continuation").into());
                }
            } else if !paths.insert(path.clone()) {
                return Err(invalid("Ambiguous ISO archive file").into());
            }
            if entry.directory {
                if !entry.final_extent {
                    return Err(invalid("Multi-extent ISO directories are not supported").into());
                }
                directories.push((path.clone(), entry.extent));
            }
            let entry_index = if let Some((_, entry_index)) = &continuation {
                entries[*entry_index].extents.push(entry.extent);
                *entry_index
            } else {
                let entry_index = entries.len();
                entries.push(Entry {
                    path,
                    directory: entry.directory,
                    modified: entry.modified,
                    extents: if entry.directory {
                        Vec::new()
                    } else {
                        vec![entry.extent]
                    },
                    special,
                    mode,
                });
                entry_index
            };
            continuation = (!entry.final_extent).then_some((entry.raw_name, entry_index));
        }
        if continuation.is_some() {
            return Err(invalid("Incomplete ISO multi-extent file").into());
        }
    }
    if matches!(names, Names::RockRidge { .. }) {
        // The folder that holds relocated directories, empty once they are listed where
        // they belong: mkisofs names it `rr_moved`, xorriso `.rr_moved`.
        let holds = |folder: &Path| {
            entries
                .iter()
                .any(|entry| entry.path.parent() == Some(folder))
        };
        let moved: Vec<PathBuf> = entries
            .iter()
            .filter(|entry| {
                entry.directory && matches!(entry.path.to_str(), Some("rr_moved" | ".rr_moved"))
            })
            .map(|entry| entry.path.clone())
            .filter(|path| !holds(path))
            .collect();
        entries.retain(|entry| !moved.contains(&entry.path));
    }
    Ok(entries)
}

fn image<'a>(
    file: File,
    budget: &'a ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
) -> io::Result<Image<'a>> {
    Ok(Image {
        length: file.metadata()?.len(),
        file,
        budget,
        checkpoint,
    })
}

pub fn indexed_file(
    archive: &Path,
    file: File,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let budget = ArchiveBudget::new(ArchiveLimits::LISTING);
    let mut image = image(file, &budget, checkpoint)?;
    let archive_origin = std::sync::Arc::new(archive.to_path_buf());
    let mut entries = index(&mut image)?
        .iter()
        .map(|entry| {
            budget.checkpoint(checkpoint)?;
            Ok(entry.file_entry(&archive_origin)?)
        })
        .collect::<Result<Vec<_>, CommandError>>()?;
    archive_links::settle(archive, &mut entries);
    Ok(entries)
}

pub fn list_iso_file(
    archive: &Path,
    file: File,
    internal: &str,
) -> Result<Vec<FileEntry>, CommandError> {
    let requested = relative_archive_path(internal)?;
    let entries = indexed_file(archive, file, &|| Ok(()))?;
    if !requested.as_os_str().is_empty()
        && !entries.iter().any(|entry| {
            entry.is_dir && !entry.is_symlink && Path::new(&entry.path) == archive.join(&requested)
        })
    {
        return Err(invalid("Archive directory not found").into());
    }
    let directory = archive.join(requested);
    Ok(entries
        .into_iter()
        .filter(|entry| Path::new(&entry.path).parent() == Some(directory.as_path()))
        .collect())
}

type EntryCallback<'a> = dyn FnMut(
        &oxyde_archive_protocol::utils::archive_io_protocol::Entry,
        Option<&mut dyn Read>,
    ) -> io::Result<()>
    + 'a;

/// The same checked ISO index, with a seekable source and streamed output only.
pub fn stream_iso<R: Read + Seek>(
    source: R,
    length: u64,
    selected: Option<&Path>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
    entry_callback: &mut EntryCallback<'_>,
    manifest_end: &mut dyn FnMut() -> io::Result<()>,
) -> Result<(), CommandError> {
    let mut image = Image {
        file: source,
        length,
        budget,
        checkpoint,
    };
    let entries = index(&mut image)?;
    let mut found = false;
    for (id, entry) in entries.iter().enumerate() {
        let chosen = selected.is_none_or(|selected| entry.path == selected);
        if chosen {
            if selected.is_some() && entry.directory {
                return Err(invalid("Archive item is not a file").into());
            }
            budget.declare_bytes(entry.size()?)?;
            found = true;
        }
        let meta = iso_meta(id as u64, entry)?;
        entry_callback(&meta, None)?;
    }
    if selected.is_some() && !found {
        return Err(invalid("Archive file not found").into());
    }
    manifest_end()?;
    for (id, entry) in entries.iter().enumerate() {
        if selected.is_some_and(|selected| entry.path != selected) {
            continue;
        }
        let meta = iso_meta(id as u64, entry)?;
        if let Some((_, target)) = &entry.special {
            entry_callback(&meta, Some(&mut target.as_slice()))?;
            continue;
        }
        let mut reader = ExtentReader {
            image: &mut image,
            extents: &entry.extents,
            index: 0,
            offset: 0,
        };
        entry_callback(&meta, Some(&mut reader))?;
    }
    Ok(())
}

fn iso_meta(
    id: u64,
    entry: &Entry,
) -> io::Result<oxyde_archive_protocol::utils::archive_io_protocol::Entry> {
    Ok(oxyde_archive_protocol::utils::archive_io_protocol::Entry {
        id,
        name: entry
            .path
            .to_str()
            .ok_or_else(|| invalid("Invalid ISO entry encoding"))?
            .replace('\\', "/"),
        directory: entry.directory,
        size: entry.size()?,
        modified: entry.modified,
        created: None,
        accessed: None,
        special: entry.special.as_ref().map(|(kind, _)| *kind),
        extras: None,
        // Images are often made without any right to write: their owner keeps it.
        mode: match entry.mode {
            Some(mode) => mode & 0o7777 | if entry.directory { 0o700 } else { 0o600 },
            None => 0,
        },
    })
}

struct ExtentReader<'a, 'b, R> {
    image: &'a mut Image<'b, R>,
    extents: &'a [Extent],
    index: usize,
    offset: u64,
}
impl<R: Read + Seek> Read for ExtentReader<'_, '_, R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        while let Some(extent) = self.extents.get(self.index) {
            if self.offset == extent.length {
                self.index += 1;
                self.offset = 0;
                continue;
            }
            let count = (extent.length - self.offset).min(bytes.len() as u64) as usize;
            if count == 0 {
                return Ok(0);
            }
            self.image
                .read_at(extent.offset + self.offset, &mut bytes[..count])?;
            self.offset += count as u64;
            return Ok(count);
        }
        Ok(0)
    }
}

pub(super) fn safe_iso_component(name: &str) -> Result<&str, CommandError> {
    relative_archive_path(name)?;
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(CommandError::ArchiveError(format!(
            "Unsafe ISO archive entry name: {name}"
        )));
    }
    Ok(name)
}

#[cfg(test)]
#[path = "archive_iso_open/tests/dates.rs"]
mod dates_tests;
