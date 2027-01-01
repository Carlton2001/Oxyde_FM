//! Untrusted worker metadata. The parent constructs every virtual path itself.
use super::archive_links::{hard_target, target_text};
use super::archive_security::relative_archive_path;
use crate::models::error::{
    ArchiveLimitFailure, ArchiveLimitKind, ArchiveListingFailure, ArchivePasswordFailure,
};
use crate::models::{
    file_entry::{ArchiveMember, FileEntry},
    CommandError,
};
use std::borrow::Borrow;
use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::Path;

pub const HANDLE_FLAG: &str = "--oxyde-archive-handle-worker-v2";
pub const LIST_FLAG: &str = "--oxyde-archive-list-worker-v2";
pub const INDEX_FLAG: &str = "--oxyde-archive-index-worker-v2";
pub const VERIFY_FLAG: &str = "--oxyde-archive-verify-worker-v2";
pub const LISTED_FLAG: &str = "--oxyde-archive-listed-worker-v2";

pub const DIRECTORY_MODE: &str = "directory";
/// A folder with the index it was taken from, read once.
pub const LISTED_MODE: &str = "directory-with-index";
pub const INDEX_MODE: &str = "index";
pub const VERIFY_MODE: &str = "verify";

pub const MAX_REPLY: usize = 32 * 1024 * 1024;
/// What the entries of a reply may take in the parent, where each repeats the archive's path
/// and has more fields than it was sent with.
const MAX_MEMORY: usize = 2 * MAX_REPLY;
const MAX_ENTRIES: usize = 100_000;
const MAX_ERROR: usize = 4096;
/// Reply statuses after the entries (0) and an error text (1).
const PASSWORD_REQUIRED: u8 = 2;
const PASSWORD_WRONG: u8 = 3;
const MAGIC: &[u8; 8] = b"OXYARCH2";
const INDEX_MAGIC: &[u8; 8] = b"OXYARIX2";
/// A folder's reply followed by the archive's index, after the length of the first.
const LISTED_MAGIC: &[u8; 8] = b"OXYARLI2";
const LISTED_HEADER: usize = LISTED_MAGIC.len() + 4;
/// What each entry has beside its name: the length of the name, the flags, the size, the date.
const ENTRY_HEADER: usize = 21;
/// Flags of an entry. A link or a special file is followed by its kind, then its target.
const DIRECTORY: u8 = 1;
const HIDDEN: u8 = 2;
const SYSTEM: u8 = 4;
const SYMLINK: u8 = 8;
const BROKEN: u8 = 16;
const MEMBER: u8 = 32;
const FLAGS: u8 = DIRECTORY | HIDDEN | SYSTEM | SYMLINK | BROKEN | MEMBER;
/// Its kind and the length of its target.
const MEMBER_HEADER: usize = 5;
#[derive(Clone, Copy)]
enum Mode {
    Directory,
    Index,
}
impl Mode {
    fn magic(self) -> &'static [u8; 8] {
        match self {
            Self::Directory => MAGIC,
            Self::Index => INDEX_MAGIC,
        }
    }
    fn validate(self, name: &str) -> io::Result<()> {
        match self {
            Self::Directory => validate_name(name),
            Self::Index => {
                let relative = relative_archive_path(name)?;
                if relative.as_os_str().is_empty()
                    || relative.to_string_lossy().replace('\\', "/") != name
                {
                    return Err(invalid());
                }
                if relative.components().count() > 64 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        ArchiveLimitFailure {
                            kind: ArchiveLimitKind::Depth,
                            limit: 64,
                        },
                    ));
                }
                Ok(())
            }
        }
    }
}

/// A worker's error is shown as is: without control or bidirectional formatting
/// characters, it cannot reorder or hide the text around it.
fn displayable(message: &str) -> String {
    message
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .collect()
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        ArchiveListingFailure::WorkerFailed,
    )
}
fn metadata_limit() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        ArchiveListingFailure::MetadataLimit,
    )
}
fn entry_limit() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        ArchiveLimitFailure {
            kind: ArchiveLimitKind::Entries,
            limit: MAX_ENTRIES as u64,
        },
    )
}
fn validate_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name == "." || name.contains(['/', '\\']) {
        return Err(invalid());
    }
    let relative = relative_archive_path(name)?;
    if relative.components().count() != 1 {
        return Err(invalid());
    }
    Ok(())
}

/// The direct children of `internal_prefix` in a whole index; deeper members show as folders.
/// Of several members of one name, the last is given, as an extraction does.
pub fn directory_entries(
    path: &Path,
    internal_prefix: &str,
    entries: impl IntoIterator<Item = impl Borrow<FileEntry>>,
) -> Result<Vec<FileEntry>, CommandError> {
    let relative_prefix = relative_archive_path(internal_prefix)?;
    // The place of each name, unless a deeper member gave it.
    let mut seen = HashMap::new();
    let mut files: Vec<FileEntry> = Vec::new();
    // A folder that the archive no longer has is an error, not an empty listing.
    let mut found = relative_prefix.as_os_str().is_empty();
    for entry in entries {
        let entry: &FileEntry = entry.borrow();
        let relative = Path::new(&entry.path)
            .strip_prefix(path)
            .map_err(|_| CommandError::ArchiveError("Invalid archive entry path".into()))?;
        let Ok(relative) = relative.strip_prefix(&relative_prefix) else {
            continue;
        };
        let mut parts = relative.components();
        let Some(first) = parts.next() else {
            // The link itself: what it leads to is listed under its own path.
            found |= !entry.is_symlink;
            continue;
        };
        found = true;
        let name = first.as_os_str().to_string_lossy().into_owned();
        let deeper = parts.next().is_some();
        let known = match seen.entry(name.clone()) {
            Entry::Vacant(vacant) => {
                vacant.insert((!deeper).then_some(files.len()));
                None
            }
            Entry::Occupied(known) => match known.get() {
                Some(place)
                    if !deeper && replaces(entry, &files[*place], &name, &relative_prefix) =>
                {
                    Some(*place)
                }
                _ => continue,
            },
        };
        let mut entry = entry.clone();
        if deeper {
            // The folder, not what is in it.
            entry.is_dir = true;
            entry.is_symlink = false;
            entry.is_broken_link = false;
            entry.archive_member = None;
        }
        if entry.is_dir {
            entry.size = 0;
        }
        entry.path = path
            .join(&relative_prefix)
            .join(&name)
            .to_string_lossy()
            .into_owned();
        entry.name = name;
        match known {
            Some(place) => files[place] = entry,
            None => files.push(entry),
        }
    }
    if !found {
        return Err(CommandError::ArchiveError(DIRECTORY_NOT_FOUND.into()));
    }
    Ok(files)
}

/// Whether `entry`, a later member called `name` in `folder`, takes the place of `known`. Not
/// over a folder, which may hold others, nor when it is a file archived twice: a hard link to
/// itself.
fn replaces(entry: &FileEntry, known: &FileEntry, name: &str, folder: &Path) -> bool {
    let itself = match entry.archive_member.as_deref() {
        Some(ArchiveMember::HardLink(target)) => {
            hard_target(target).is_some_and(|target| Path::new(&target) == folder.join(name))
        }
        _ => false,
    };
    !itself && (entry.is_dir || !known.is_dir)
}

/// Leaves one entry of each name, which is its whole path here.
fn keep_last(entries: &mut Vec<FileEntry>) {
    let mut places = HashMap::with_capacity(entries.len());
    let mut kept: Vec<FileEntry> = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        match places.entry(entry.name.clone()) {
            Entry::Vacant(vacant) => {
                vacant.insert(kept.len());
                kept.push(entry);
            }
            Entry::Occupied(place) => {
                let known = &mut kept[*place.get()];
                if replaces(&entry, known, &entry.name, Path::new("")) {
                    *known = entry;
                }
            }
        }
    }
    *entries = kept;
}

pub const DIRECTORY_NOT_FOUND: &str = "Archive directory not found";

/// Validate the entire reply before writing any byte, allowing a typed error
/// reply instead of a partially published list if metadata exceeds its budget.
pub fn encode(
    result: Result<Vec<FileEntry>, CommandError>,
    output: &mut impl Write,
) -> io::Result<()> {
    encode_mode(result, output, Mode::Directory)
}

/// Of several members of one name, the last is given, as in a folder.
pub fn encode_index(
    mut result: Result<Vec<FileEntry>, CommandError>,
    archive: &Path,
    output: &mut impl Write,
) -> io::Result<()> {
    if let Ok(entries) = &mut result {
        for entry in entries.iter_mut() {
            let relative = Path::new(&entry.path)
                .strip_prefix(archive)
                .map_err(|_| invalid())?;
            entry.name = relative.to_string_lossy().replace('\\', "/");
        }
        keep_last(entries);
    }
    encode_mode(result, output, Mode::Index)
}
fn encode_mode(
    result: Result<Vec<FileEntry>, CommandError>,
    output: &mut impl Write,
    mode: Mode,
) -> io::Result<()> {
    match result {
        Ok(entries) => {
            if entries.len() > MAX_ENTRIES {
                return Err(entry_limit());
            }
            let mut size = 13usize;
            let mut seen = HashSet::new();
            for entry in &entries {
                mode.validate(&entry.name)?;
                if !seen.insert(&entry.name) {
                    return Err(invalid());
                }
                size = size
                    .checked_add(ENTRY_HEADER)
                    .and_then(|n| n.checked_add(entry.name.len()))
                    .and_then(|n| n.checked_add(member_size(entry)))
                    .ok_or_else(metadata_limit)?;
                if size > MAX_REPLY {
                    return Err(metadata_limit());
                }
            }
            output.write_all(mode.magic())?;
            output.write_all(&[0])?;
            output.write_all(&(entries.len() as u32).to_le_bytes())?;
            for entry in entries {
                write_entry(&entry, entry.name.as_bytes(), output)?;
            }
        }
        // Its own status: the parent never recognizes a refusal in a worker's text.
        Err(CommandError::ArchivePassword(failure)) => {
            output.write_all(mode.magic())?;
            output.write_all(&[match failure {
                ArchivePasswordFailure::Required => PASSWORD_REQUIRED,
                ArchivePasswordFailure::Wrong => PASSWORD_WRONG,
            }])?;
            output.write_all(&0u32.to_le_bytes())?;
        }
        Err(error) => {
            let detail = error.to_string();
            let mut end = detail.len().min(MAX_ERROR);
            while !detail.is_char_boundary(end) {
                end -= 1;
            }
            output.write_all(mode.magic())?;
            output.write_all(&[1])?;
            output.write_all(&(end as u32).to_le_bytes())?;
            output.write_all(&detail.as_bytes()[..end])?;
        }
    }
    output.flush()
}

fn member_size(entry: &FileEntry) -> usize {
    entry.archive_member.as_deref().map_or(0, |member| {
        MEMBER_HEADER + member.target().map_or(0, str::len)
    })
}

/// Its name comes last.
fn write_entry(entry: &FileEntry, name: &[u8], output: &mut impl Write) -> io::Result<()> {
    output.write_all(&(name.len() as u32).to_le_bytes())?;
    let flags = [
        (entry.is_dir, DIRECTORY),
        (entry.is_hidden, HIDDEN),
        (entry.is_system, SYSTEM),
        (entry.is_symlink, SYMLINK),
        (entry.is_broken_link, BROKEN),
        (entry.archive_member.is_some(), MEMBER),
    ];
    let flags = flags.iter().filter(|(set, _)| *set);
    output.write_all(&[flags.fold(0, |flags, (_, flag)| flags | flag)])?;
    output.write_all(&entry.size.to_le_bytes())?;
    output.write_all(&entry.modified.to_le_bytes())?;
    if let Some(member) = entry.archive_member.as_deref() {
        let kind = match member {
            ArchiveMember::SymbolicLink(None) => 0u8,
            ArchiveMember::SymbolicLink(Some(_)) => 1,
            ArchiveMember::HardLink(_) => 2,
            ArchiveMember::UnreadableLink => 3,
            ArchiveMember::Special => 4,
        };
        let target = member.target().unwrap_or_default();
        output.write_all(&[kind])?;
        output.write_all(&(target.len() as u32).to_le_bytes())?;
        output.write_all(target.as_bytes())?;
    }
    output.write_all(name)
}

fn read_member(input: &mut &[u8]) -> io::Result<ArchiveMember> {
    let mut kind = [0];
    input.read_exact(&mut kind)?;
    let length = read_u32(input)? as usize;
    let target = text(input, length)?;
    let checked = || target_text(target.as_bytes()).map(Into::into);
    match (kind[0], target.is_empty()) {
        (0, true) => Some(ArchiveMember::SymbolicLink(None)),
        (1, false) => checked().map(|target| ArchiveMember::SymbolicLink(Some(target))),
        (2, false) => checked().map(ArchiveMember::HardLink),
        (3, true) => Some(ArchiveMember::UnreadableLink),
        (4, true) => Some(ArchiveMember::Special),
        _ => None,
    }
    .ok_or_else(invalid)
}

/// The reply of [`encode_index`], whose names are not checked here: the reader of the format
/// has done it, the parent does it again before it keeps anything, and the folder this
/// index travels with waits for it. None when the parent could not keep it for its size.
fn unchecked_index(entries: &[FileEntry], archive: &Path) -> Option<Vec<u8>> {
    if entries.len() > MAX_ENTRIES || metadata_size(entries.len(), archive).is_err() {
        return None;
    }
    let archive = archive.to_string_lossy();
    let mut index = Vec::with_capacity(
        entries
            .iter()
            .map(|entry| {
                ENTRY_HEADER + entry.path.len().saturating_sub(archive.len()) + member_size(entry)
            })
            .sum::<usize>()
            + 13,
    );
    index.extend_from_slice(INDEX_MAGIC);
    index.push(0);
    index.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        let name = entry
            .path
            .strip_prefix(&*archive)?
            .strip_prefix(std::path::MAIN_SEPARATOR)?;
        write_entry(entry, name.as_bytes(), &mut index).ok()?;
        let start = index.len() - name.len();
        for byte in &mut index[start..] {
            if *byte == b'\\' {
                *byte = b'/';
            }
        }
    }
    Some(index)
}

/// The reply to a folder's listing, with the index of the archive when both fit: the
/// folder never fails, nor waits for a second read, because of the index beside it.
pub fn encode_listed(
    entries: Result<Vec<FileEntry>, CommandError>,
    archive: &Path,
    internal: &str,
    output: &mut impl Write,
) -> io::Result<()> {
    let entries = match entries {
        Ok(entries) => entries,
        Err(error) => return encode(Err(error), output),
    };
    let mut folder = Vec::new();
    encode(directory_entries(archive, internal, &entries), &mut folder)?;
    let index = unchecked_index(&entries, archive)
        .filter(|index| LISTED_HEADER + folder.len() + index.len() <= MAX_REPLY);
    if index.is_some() {
        output.write_all(LISTED_MAGIC)?;
        output.write_all(&(folder.len() as u32).to_le_bytes())?;
    }
    output.write_all(&folder)?;
    if let Some(index) = index {
        output.write_all(&index)?;
    }
    output.flush()
}

/// A folder of an archive, with the reply of the index it was taken from if any.
pub struct Listed {
    pub entries: Vec<FileEntry>,
    pub index: Option<IndexReply>,
}

/// An index received beside a folder, not validated yet: that takes time a listing
/// must not wait for.
pub struct IndexReply {
    bytes: Vec<u8>,
    start: usize,
}

impl IndexReply {
    pub fn size(&self) -> usize {
        self.bytes.len() - self.start
    }

    /// None when the worker's index is refused.
    pub fn validate(&self, archive: &Path) -> Option<Vec<FileEntry>> {
        decode_index(&self.bytes[self.start..], archive, &|| Ok(())).ok()
    }
}

/// Decodes the reply of [`encode_listed`]; only the folder decides of the result.
pub fn decode_listed(
    bytes: Vec<u8>,
    archive: &Path,
    internal: &str,
) -> Result<Listed, CommandError> {
    let split = bytes.strip_prefix(LISTED_MAGIC).and_then(|rest| {
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let length = u32::from_le_bytes(*length) as usize;
        (length <= rest.len()).then_some(LISTED_HEADER + length)
    });
    let folder = match split {
        Some(start) => &bytes[LISTED_HEADER..start],
        None => &bytes[..],
    };
    Ok(Listed {
        entries: decode(folder, archive, internal)?,
        index: split.map(|start| IndexReply { bytes, start }),
    })
}

/// The memory of `count` entries rebuilt under `parent`, names left out. Reconstructed
/// paths repeat the trusted archive prefix: a bounded wire reply alone would still allow
/// huge parent allocations for long paths.
fn metadata_size(count: usize, parent: &Path) -> io::Result<usize> {
    std::mem::size_of::<FileEntry>()
        .checked_add(parent.to_string_lossy().len())
        .and_then(|n| n.checked_add(1))
        .and_then(|per_entry| count.checked_mul(per_entry))
        .filter(|size| *size <= MAX_MEMORY)
        .ok_or_else(metadata_limit)
}

fn read_u32(input: &mut &[u8]) -> io::Result<u32> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}
fn read_u64(input: &mut &[u8]) -> io::Result<u64> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}
fn text<'a>(input: &mut &'a [u8], length: usize) -> io::Result<&'a str> {
    if length > input.len() {
        return Err(invalid());
    }
    let (value, rest) = input.split_at(length);
    *input = rest;
    std::str::from_utf8(value).map_err(|_| invalid())
}

pub fn decode(
    bytes: &[u8],
    archive: &Path,
    internal: &str,
) -> Result<Vec<FileEntry>, CommandError> {
    decode_mode(bytes, archive, internal, Mode::Directory, &|| Ok(()))
}
pub fn decode_index(
    bytes: &[u8],
    archive: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    decode_mode(bytes, archive, "", Mode::Index, checkpoint)
}
fn decode_mode(
    bytes: &[u8],
    archive: &Path,
    internal: &str,
    mode: Mode,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    decode_io(bytes, archive, internal, mode, checkpoint).map_err(|error| {
        if error.kind() == io::ErrorKind::Interrupted {
            return CommandError::IoError(error.to_string());
        }
        let detail = error.to_string();
        CommandError::ArchiveError(
            if ArchiveListingFailure::from_message(&detail).is_some()
                || ArchiveLimitFailure::from_message(&detail).is_some()
            {
                detail
            } else {
                ArchiveListingFailure::WorkerFailed.to_string()
            },
        )
    })?
}
fn decode_io(
    mut bytes: &[u8],
    archive: &Path,
    internal: &str,
    mode: Mode,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Result<Vec<FileEntry>, CommandError>> {
    checkpoint()?;
    if bytes.len() > MAX_REPLY {
        return Err(metadata_limit());
    }
    let parent = archive.join(relative_archive_path(internal)?);
    let archive_path = std::sync::Arc::new(archive.to_path_buf());
    let mut magic = [0; 8];
    bytes.read_exact(&mut magic)?;
    if &magic != mode.magic() {
        return Err(invalid());
    }
    let mut status = [0];
    bytes.read_exact(&mut status)?;
    let count = read_u32(&mut bytes)? as usize;
    if status == [1] {
        if count > MAX_ERROR || bytes.len() != count {
            return Err(invalid());
        }
        let text = displayable(text(&mut bytes, count)?);
        return Ok(Err(CommandError::ArchiveError(
            ArchivePasswordFailure::neutralize(&text),
        )));
    }
    if let Some(failure) = match status[0] {
        PASSWORD_REQUIRED => Some(ArchivePasswordFailure::Required),
        PASSWORD_WRONG => Some(ArchivePasswordFailure::Wrong),
        _ => None,
    } {
        if count != 0 || !bytes.is_empty() {
            return Err(invalid());
        }
        return Ok(Err(failure.into()));
    }
    if status != [0] {
        return Err(invalid());
    }
    if count > MAX_ENTRIES {
        return Err(entry_limit());
    }
    // Reject advertised allocation counts that cannot fit even their headers.
    if count > bytes.len() / (ENTRY_HEADER + 1) {
        return Err(invalid());
    }
    let mut metadata_bytes = metadata_size(count, &parent)?;
    let mut entries = Vec::new();
    entries.try_reserve_exact(count).map_err(|_| invalid())?;
    let mut seen = HashSet::new();
    for _ in 0..count {
        checkpoint()?;
        let length = read_u32(&mut bytes)? as usize;
        let mut flags = [0];
        bytes.read_exact(&mut flags)?;
        let flag = |flag: u8| flags[0] & flag != 0;
        // Only what the archive calls a link shows as one.
        if flag(!FLAGS) || (flag(BROKEN) && !flag(SYMLINK)) || (flag(SYMLINK) && !flag(MEMBER)) {
            return Err(invalid());
        }
        let size = read_u64(&mut bytes)?;
        let modified = read_u64(&mut bytes)?;
        let member = flag(MEMBER)
            .then(|| read_member(&mut bytes).map(Box::new))
            .transpose()?;
        let name = text(&mut bytes, length)?;
        mode.validate(name)?;
        let relative = relative_archive_path(name)?;
        metadata_bytes = name
            .len()
            .checked_mul(2)
            .and_then(|n| metadata_bytes.checked_add(n))
            .and_then(|n| {
                n.checked_add(member.as_deref().map_or(0, |member| {
                    std::mem::size_of::<ArchiveMember>() + member.target().map_or(0, str::len)
                }))
            })
            .ok_or_else(metadata_limit)?;
        if metadata_bytes > MAX_MEMORY {
            return Err(metadata_limit());
        }
        if !seen.insert(name) {
            return Err(invalid());
        }
        entries.push(FileEntry {
            archive_path: Some(archive_path.clone()),
            name: match mode {
                Mode::Directory => name.into(),
                Mode::Index => relative
                    .file_name()
                    .ok_or_else(invalid)?
                    .to_string_lossy()
                    .into_owned(),
            },
            path: parent.join(&relative).to_string_lossy().into_owned(),
            archive_member: member,
            is_dir: flag(DIRECTORY),
            is_hidden: flag(HIDDEN),
            is_system: flag(SYSTEM),
            is_symlink: flag(SYMLINK),
            is_broken_link: flag(BROKEN),
            size,
            modified,
            ..FileEntry::default()
        });
    }
    if !bytes.is_empty() {
        return Err(invalid());
    }
    checkpoint()?;
    Ok(Ok(entries))
}

#[cfg(test)]
#[path = "archive_listing_protocol/tests/display.rs"]
mod display_tests;

#[cfg(test)]
#[path = "archive_listing_protocol/tests/links.rs"]
mod link_tests;

#[cfg(test)]
#[path = "archive_listing_protocol/tests/listed.rs"]
mod listed_tests;

#[cfg(test)]
#[path = "archive_listing_protocol/tests/passwords.rs"]
mod password_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn bytes(name: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        encode(
            Ok(vec![FileEntry {
                name: name.into(),
                path: "C:\\untrusted\\injected".into(),
                size: 12,
                modified: 34,
                ..FileEntry::default()
            }]),
            &mut bytes,
        )
        .unwrap();
        bytes
    }
    #[test]
    fn reply_preserves_metadata_but_reconstructs_paths_and_refuses_every_truncation() {
        let bytes = bytes("école.txt");
        let archive = Path::new("selected.zip");
        let entry = decode(&bytes, archive, "safe").unwrap().remove(0);
        assert_eq!(
            entry.path,
            archive.join("safe").join("école.txt").to_string_lossy()
        );
        assert_eq!((entry.size, entry.modified), (12, 34));
        assert!(!entry.is_symlink && entry.original_path.is_none());
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], archive, "").is_err(), "{end}");
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(decode(&extra, archive, "").is_err());
    }
    #[test]
    fn hostile_names_counts_flags_duplicates_and_utf8_are_rejected_before_publication() {
        let archive = Path::new("selected.zip");
        for name in ["..", "C:", "a/b", "a\\b", "NUL", "a.", "a ", "", ".", "\0"] {
            // Windows naming rules only apply on Windows.
            if !cfg!(windows) && matches!(name, "C:" | "NUL" | "a." | "a ") {
                continue;
            }
            let mut output = Vec::new();
            assert!(encode(
                Ok(vec![FileEntry {
                    name: name.into(),
                    ..FileEntry::default()
                }]),
                &mut output
            )
            .is_err());
            assert!(output.is_empty());
            let mut reply = bytes("a");
            reply.truncate(13);
            reply.extend_from_slice(&(name.len() as u32).to_le_bytes());
            reply.push(0);
            reply.extend_from_slice(&[0; 16]);
            reply.extend_from_slice(name.as_bytes());
            assert!(decode(&reply, archive, "").is_err(), "{name:?}");
        }
        for count in [u32::MAX, 100001, 100000] {
            let mut reply = bytes("a");
            reply[9..13].copy_from_slice(&count.to_le_bytes());
            assert!(decode(&reply, archive, "").is_err());
        }
        let mut reply = bytes("a");
        reply[17] = 64;
        assert!(decode(&reply, archive, "").is_err());
        let mut reply = bytes("a");
        *reply.last_mut().unwrap() = 255;
        assert!(decode(&reply, archive, "").is_err());
        let mut reply = bytes("a");
        reply[9..13].copy_from_slice(&2u32.to_le_bytes());
        reply.extend_from_within(13..);
        assert!(decode(&reply, archive, "").is_err());
        assert!(decode(&bytes("a"), archive, "../outside").is_err());
    }
    #[test]
    fn metadata_limit_is_distinct_from_decompressed_size_and_errors_remain_typed() {
        let mut output = Vec::new();
        let entry = FileEntry {
            name: "a".repeat(MAX_REPLY),
            ..FileEntry::default()
        };
        let error = encode(Ok(vec![entry]), &mut output).unwrap_err();
        assert!(matches!(
            ArchiveListingFailure::from_message(&error.to_string()),
            Some(ArchiveListingFailure::MetadataLimit)
        ));
        assert!(output.is_empty());
        let error = ArchiveLimitFailure {
            kind: ArchiveLimitKind::Seconds,
            limit: 120,
        };
        encode(
            Err(CommandError::ArchiveError(error.to_string())),
            &mut output,
        )
        .unwrap();
        assert_eq!(
            ArchiveLimitFailure::from_message(
                &decode(&output, Path::new("a.zip"), "")
                    .unwrap_err()
                    .to_string()
            )
            .unwrap(),
            error
        );
    }

    #[test]
    fn long_trusted_prefix_cannot_amplify_a_small_reply_into_unbounded_parent_paths() {
        let entries = (0..2200)
            .map(|index| FileEntry {
                name: format!("f{index}"),
                ..FileEntry::default()
            })
            .collect();
        let mut bytes = Vec::new();
        encode(Ok(entries), &mut bytes).unwrap();
        assert!(bytes.len() < 64 * 1024);
        let prefix = "p".repeat(32700);
        let error = decode(&bytes, Path::new(&prefix), "").unwrap_err();
        assert!(matches!(
            ArchiveListingFailure::from_message(&error.to_string()),
            Some(ArchiveListingFailure::MetadataLimit)
        ));
    }
    #[test]
    fn index_preserves_full_paths_and_basename_without_accepting_directory_reply_or_foreign_roots()
    {
        let archive = Path::new("selected.zip");
        let entries = ["docs/école.txt", "other/école.txt"]
            .into_iter()
            .map(|relative| FileEntry {
                name: "école.txt".into(),
                path: archive.join(relative).to_string_lossy().into_owned(),
                size: 12,
                modified: 34,
                ..FileEntry::default()
            })
            .collect();
        let mut reply = Vec::new();
        encode_index(Ok(entries), archive, &mut reply).unwrap();
        let entries = decode_index(&reply, archive, &|| Ok(())).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|entry| entry.name == "école.txt" && entry.size == 12 && entry.modified == 34));
        assert_eq!(
            entries[0].path,
            archive.join("docs").join("école.txt").to_string_lossy()
        );
        assert_ne!(entries[0].path, entries[1].path);
        assert!(decode(&reply, archive, "").is_err());
        assert!(decode_index(&bytes("a"), archive, &|| Ok(())).is_err());
        let mut output = Vec::new();
        assert!(encode_index(
            Ok(vec![FileEntry {
                path: "foreign.txt".into(),
                ..FileEntry::default()
            }]),
            archive,
            &mut output
        )
        .is_err());
        assert!(output.is_empty());
        for end in 0..reply.len() {
            assert!(decode_index(&reply[..end], archive, &|| Ok(())).is_err());
        }
    }
    #[test]
    fn index_rejects_escaping_aliases_duplicate_paths_and_depth_before_publication() {
        let archive = Path::new("selected.zip");
        let deep = std::iter::repeat_n("a", 65).collect::<Vec<_>>().join("/");
        for name in [
            "../outside",
            "C:/outside",
            "/outside",
            "a/./b",
            "a//b",
            "a\\b",
            "a/../b",
            "a/NUL",
            &deep,
        ] {
            // Windows naming rules only apply on Windows.
            if !cfg!(windows) && matches!(name, "C:/outside" | "a/NUL") {
                continue;
            }
            let mut reply = INDEX_MAGIC.to_vec();
            reply.push(0);
            reply.extend_from_slice(&1u32.to_le_bytes());
            reply.extend_from_slice(&(name.len() as u32).to_le_bytes());
            reply.push(0);
            reply.extend_from_slice(&[0; 16]);
            reply.extend_from_slice(name.as_bytes());
            assert!(decode_index(&reply, archive, &|| Ok(())).is_err(), "{name}");
        }
        let mut reply = INDEX_MAGIC.to_vec();
        reply.extend_from_slice(&bytes("a")[8..]);
        reply[9..13].copy_from_slice(&2u32.to_le_bytes());
        reply.extend_from_within(13..);
        assert!(decode_index(&reply, archive, &|| Ok(())).is_err());
    }
    #[test]
    fn index_decoding_cancellation_discards_partial_results() {
        let archive = Path::new("selected.zip");
        let mut reply = Vec::new();
        let entries = (0..3)
            .map(|index| FileEntry {
                path: archive
                    .join(format!("docs/f{index}"))
                    .to_string_lossy()
                    .into_owned(),
                ..FileEntry::default()
            })
            .collect();
        encode_index(Ok(entries), archive, &mut reply).unwrap();
        let calls = std::cell::Cell::new(0);
        let checkpoint = || {
            calls.set(calls.get() + 1);
            if calls.get() >= 3 {
                Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
            } else {
                Ok(())
            }
        };
        let error = decode_index(&reply, archive, &checkpoint).unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert!(ArchiveListingFailure::from_message(&error.to_string()).is_none());
    }
}
