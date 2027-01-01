//! Independent bounded TAR record verification; no tar codec is called here.
//! Covers plain TAR payloads/names/types/targets/mode/mtime, not compressed containers.
use super::{
    archive_io_protocol::{Entry, Extras, Special, MAX_NAME},
    archive_io_stream::WindowReader,
    archive_limits::{ArchiveBudget, ArchiveLimits},
    archive_links::{hard_target, target_text},
    archive_security::relative_archive_path,
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub name: PathBuf,
    pub directory: bool,
    pub size: u64,
    pub mode: u32,
    pub modified: Option<i64>,
    pub hash: Option<blake3::Hash>,
    /// Then `size` and `hash` are those of its target.
    pub special: Option<Special>,
    /// A later member has its name.
    pub replaced: bool,
    /// Only of an archive written here.
    pub extras: Option<Box<Extras>>,
}
pub(crate) fn failure() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, FidelityFailure::Records)
}
#[derive(Debug)]
#[cfg_attr(test, allow(dead_code))]
enum FidelityFailure {
    Records,
}
impl std::fmt::Display for FidelityFailure {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str("Archive fidelity verification failed")
    }
}
impl std::error::Error for FidelityFailure {}
#[cfg(not(test))]
pub(crate) fn source_error(error: io::Error) -> io::Error {
    match error.get_ref() {
        Some(cause) if cause.is::<FidelityFailure>() => {
            io::Error::other(crate::models::error::ArchiveProcessingFailure)
        }
        _ => error,
    }
}
/// The name of a member that another replaces. `records` then lose those replaced, as the
/// codec does not send them.
#[cfg(not(test))]
pub(crate) fn keep_last(records: &mut Vec<Record>) -> Option<String> {
    let replaced = records.iter().find(|record| record.replaced)?;
    let name = replaced.name.to_string_lossy().replace('\\', "/");
    records.retain(|record| !record.replaced);
    Some(name)
}
fn number(bytes: &[u8]) -> io::Result<u64> {
    if bytes[0] & 0x80 != 0 {
        if bytes[0] != 0x80 {
            return Err(failure());
        }
        return bytes[1..].iter().try_fold(0u64, |value, byte| {
            value
                .checked_mul(256)
                .and_then(|n| n.checked_add(u64::from(*byte)))
                .ok_or_else(failure)
        });
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| failure())?
        .trim_matches([' ', '\0']);
    if text.is_empty() {
        return Ok(0);
    }
    if !text.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
        return Err(failure());
    }
    u64::from_str_radix(text, 8).map_err(|_| failure())
}
fn text(bytes: &[u8]) -> io::Result<String> {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end])
        .map(str::to_owned)
        .map_err(|_| failure())
}
/// What the PAX records of a member replace in its header.
#[derive(Default)]
struct Extended {
    path: Option<String>,
    size: Option<u64>,
    target: Option<Vec<u8>>,
    /// Every one, as it is.
    records: Vec<(Vec<u8>, Vec<u8>)>,
}
fn pax(bytes: &[u8]) -> io::Result<Extended> {
    let Extended {
        mut path,
        mut size,
        mut target,
        mut records,
    } = Extended::default();
    let mut offset = 0;
    while offset < bytes.len() {
        let rest = &bytes[offset..];
        let space = rest
            .iter()
            .position(|byte| *byte == b' ')
            .ok_or_else(failure)?;
        let length = std::str::from_utf8(&rest[..space])
            .map_err(|_| failure())?
            .parse::<usize>()
            .map_err(|_| failure())?;
        if length <= space + 2 || length > rest.len() || rest[length - 1] != b'\n' {
            return Err(failure());
        }
        let field = &rest[space + 1..length - 1];
        let equal = field
            .iter()
            .position(|byte| *byte == b'=')
            .ok_or_else(failure)?;
        let key = std::str::from_utf8(&field[..equal]).map_err(|_| failure())?;
        // Values may be binary (extended attributes): only decode the used ones.
        let value = || std::str::from_utf8(&field[equal + 1..]).map_err(|_| failure());
        match key {
            "path" if path.is_none() => {
                let value = value()?;
                if value.len() > MAX_NAME {
                    return Err(failure());
                }
                path = Some(value.to_owned());
            }
            "size" if size.is_none() => size = Some(value()?.parse().map_err(|_| failure())?),
            "linkpath" if target.is_none() => target = Some(field[equal + 1..].to_vec()),
            "path" | "size" | "linkpath" => return Err(failure()),
            key if key.starts_with("GNU.sparse.") => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "PAX sparse TAR members are not supported",
                ))
            }
            // Owners, times, comments and extended attributes change neither
            // the member's name, type, size nor content; the codecs ignore
            // them too (the date comes from the header).
            _ => {}
        }
        records.push((field[..equal].to_vec(), field[equal + 1..].to_vec()));
        offset += length;
    }
    Ok(Extended {
        path,
        size,
        target,
        records,
    })
}

/// The archive, its headers read many at a time: small members leave few bytes between them.
type Source<'a> = WindowReader<&'a mut File>;

/// GNU sparse map (`S`): four blocks in the header, then 21 per extension
/// header while the extension flag is set. Calls `visit` with each data
/// block's offset in the file and its length, after the same checks as the
/// tar crate. Returns the extension header count and the real size.
fn sparse_map(
    file: &mut Source<'_>,
    header: &[u8; 512],
    start: u64,
    length: u64,
    stored: u64,
    visit: &mut dyn FnMut(&mut Source<'_>, u64, u64) -> io::Result<()>,
) -> io::Result<(u64, u64)> {
    if &header[257..265] != b"ustar  \0" {
        return Err(failure());
    }
    let real = number(&header[483..495])?;
    let (mut current, mut remaining) = (0u64, stored);
    let mut block = |file: &mut Source<'_>, entry: &[u8]| -> io::Result<()> {
        // An empty slot has a NUL first byte in either field.
        if entry[0] == 0 || entry[12] == 0 {
            return Ok(());
        }
        let (start, size) = (number(&entry[..12])?, number(&entry[12..24])?);
        if (size != 0 && !(stored - remaining).is_multiple_of(512)) || start < current {
            return Err(failure());
        }
        current = start.checked_add(size).ok_or_else(failure)?;
        remaining = remaining.checked_sub(size).ok_or_else(failure)?;
        visit(file, start, size)
    };
    for entry in header[386..482].chunks(24) {
        block(file, entry)?;
    }
    let mut extended = header[482] != 0;
    let mut extensions = 0u64;
    let mut buffer = [0u8; 512];
    while extended {
        let position = start.checked_add(extensions * 512).ok_or_else(failure)?;
        if length.saturating_sub(position) < 512 {
            return Err(failure());
        }
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(&mut buffer)?;
        extensions += 1;
        for entry in buffer[..504].chunks(24) {
            block(file, entry)?;
        }
        extended = buffer[504] != 0;
    }
    if current != real || remaining != 0 {
        return Err(failure());
    }
    Ok((extensions, real))
}

pub(crate) fn scan(
    file: &mut File,
    limits: ArchiveLimits,
    selected: Option<&str>,
    contents: bool,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Record>> {
    scan_impl(file, limits, selected, contents, false, checkpoint)
}
pub(crate) fn scan_canonical(
    file: &mut File,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Record>> {
    scan_impl(file, limits, None, true, true, checkpoint)
}
fn scan_impl(
    file: &mut File,
    limits: ArchiveLimits,
    selected: Option<&str>,
    contents: bool,
    canonical: bool,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<Vec<Record>> {
    let budget = ArchiveBudget::new(limits);
    let selected = selected.map(relative_archive_path).transpose()?;
    let length = file.metadata()?.len();
    let file = &mut WindowReader::new(file, 64 * 1024);
    let mut offset = 0u64;
    let mut records = Vec::new();
    let mut names = HashMap::new();
    let mut name_bytes = 0usize;
    let mut long_name = None;
    let mut long_link: Option<Vec<u8>> = None;
    let mut extended = None;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        budget.checkpoint(checkpoint)?;
        if length.saturating_sub(offset) < 512 {
            return Err(failure());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut header = [0; 512];
        file.read_exact(&mut header)?;
        offset += 512;
        if header == [0; 512] {
            if long_name.is_some()
                || long_link.is_some()
                || extended.is_some()
                || length.saturating_sub(offset) < 512
            {
                return Err(failure());
            }
            file.read_exact(&mut header)?;
            offset += 512;
            if header != [0; 512] {
                return Err(failure());
            }
            while offset < length {
                budget.checkpoint(checkpoint)?;
                let count = (length - offset).min(buffer.len() as u64) as usize;
                file.read_exact(&mut buffer[..count])?;
                if buffer[..count].iter().any(|byte| *byte != 0) {
                    return Err(failure());
                }
                offset += count as u64;
            }
            if selected.is_some()
                && !records.iter().any(|record: &Record| {
                    !record.directory && selected.as_ref() == Some(&record.name)
                })
            {
                return Err(failure());
            }
            return Ok(records);
        }
        let checksum: u64 = header
            .iter()
            .enumerate()
            .map(|(index, byte)| {
                if (148..156).contains(&index) {
                    32
                } else {
                    u64::from(*byte)
                }
            })
            .sum();
        if number(&header[148..156])? != checksum {
            return Err(failure());
        }
        // Members have the owners they were given, compared with the others of their records.
        if canonical
            && matches!(header[156], b'L' | b'K' | b'x')
            && (number(&header[108..116])? != 0
                || number(&header[116..124])? != 0
                || header[265..329].iter().any(|byte| *byte != 0))
        {
            return Err(failure());
        }
        let mut size = number(&header[124..136])?;
        let kind = header[156];
        if canonical
            && !matches!(kind, b'1' | b'2')
            && header[157..257].iter().any(|byte| *byte != 0)
        {
            return Err(failure());
        }
        if kind == b'g' {
            // A PAX global header describes the archive, not a member.
            if canonical || long_name.is_some() || long_link.is_some() || extended.is_some() {
                return Err(failure());
            }
            offset = offset
                .checked_add(size)
                .and_then(|n| n.checked_add((512 - size % 512) % 512))
                .filter(|end| *end <= length)
                .ok_or_else(failure)?;
            continue;
        }
        if matches!(kind, b'L' | b'K' | b'x') {
            // Extended attributes can make PAX records longer than a name.
            let limit = if kind == b'x' {
                96 * 1024
            } else {
                MAX_NAME * 2 + 1024
            };
            let pending = match kind {
                b'L' => long_name.is_some() || extended.is_some(),
                b'K' => long_link.is_some(),
                _ => long_name.is_some() || extended.is_some(),
            };
            if size > limit as u64 || pending {
                return Err(failure());
            }
            let end = offset
                .checked_add(size)
                .and_then(|n| n.checked_add((512 - size % 512) % 512))
                .filter(|end| *end <= length)
                .ok_or_else(failure)?;
            let mut bytes = vec![0; size as usize];
            file.read_exact(&mut bytes)?;
            match kind {
                b'L' => long_name = Some(text(&bytes)?),
                b'K' => {
                    if bytes.last() == Some(&0) {
                        bytes.pop();
                    }
                    long_link = Some(bytes);
                }
                _ => extended = Some(pax(&bytes)?),
            }
            if canonical {
                let padding = (end - offset - size) as usize;
                file.read_exact(&mut buffer[..padding])?;
                if buffer[..padding].iter().any(|byte| *byte != 0) {
                    return Err(failure());
                }
            }
            offset = end;
            continue;
        }
        // Contiguous (`7`) and GNU sparse (`S`) members are files.
        let mut special = match kind {
            0 | b'0' | b'5' | b'7' | b'S' => None,
            b'1' => Some(Special::HardLink),
            b'2' => Some(Special::SymbolicLink),
            b'3' | b'4' | b'6' => Some(Special::Device),
            _ => return Err(failure()),
        };
        if canonical && matches!(kind, b'S' | b'3' | b'4' | b'6') {
            return Err(failure());
        }
        let directory = kind == b'5';
        let sparse = kind == b'S';
        let long_link = long_link.take();
        if sparse && extended.is_some() {
            return Err(failure());
        }
        let Extended {
            path,
            size: override_size,
            target,
            records: told,
        } = extended.take().unwrap_or_default();
        // The header name only counts without a long one, as in the tar crate:
        // GNU tar cuts it at 100 bytes, possibly inside a character.
        let name = match (long_name.take(), path) {
            (Some(name), _) | (None, Some(name)) => name,
            (None, None) => {
                let name = text(&header[..100])?;
                let prefix = if &header[257..263] == b"ustar\0" && &header[263..265] == b"00" {
                    text(&header[345..500])?
                } else {
                    String::new()
                };
                if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{name}")
                }
            }
        };
        if let Some(value) = override_size {
            size = value;
        }
        // Stored bytes in the archive; `size` becomes the member's real size.
        let mut stored = size;
        let headers = offset;
        if sparse {
            let (extensions, real) =
                sparse_map(file, &header, offset, length, size, &mut |_, _, _| Ok(()))?;
            offset = offset.checked_add(extensions * 512).ok_or_else(failure)?;
            (stored, size) = (size, real);
        }
        // The bytes stored with a link repeat what it shares: neither read nor counted.
        let mut target = match special {
            Some(Special::HardLink | Special::SymbolicLink) => {
                let end = header[157..257].iter().position(|byte| *byte == 0);
                let short = &header[157..157 + end.unwrap_or(100)];
                long_link.or(target).unwrap_or_else(|| short.to_vec())
            }
            _ => Vec::new(),
        };
        if !matches!(special, None | Some(Special::Device)) && target_text(&target).is_none() {
            special = Some(Special::UnreadableLink);
            target.clear();
        }
        if special.is_some() {
            size = target.len() as u64;
        }
        let name = relative_archive_path(&name)?;
        name_bytes = name_bytes
            .checked_add(name.to_string_lossy().len())
            .filter(|bytes| *bytes <= super::archive_io_state::MAX_MANIFEST_NAMES)
            .ok_or_else(failure)?;
        if (!directory && name.as_os_str().is_empty())
            || name.to_string_lossy().len() > MAX_NAME
            || (directory && size != 0)
        {
            return Err(failure());
        }
        let key = super::archive_io_state::name_key(&name);
        // A file with several names, archived twice, is a link to itself.
        let itself = special == Some(Special::HardLink)
            && names.contains_key(&key)
            && target_text(&target)
                .and_then(hard_target)
                .is_some_and(|target| name == std::path::Path::new(&target));
        if !itself {
            if let Some(before) = names.insert(key, records.len()) {
                let before: &mut Record = &mut records[before];
                // Names that only differ by case are two files, for which there is one place.
                if canonical || before.name != name {
                    return Err(failure());
                }
                before.replaced = true;
            }
        }
        let chosen = selected.as_ref().is_none_or(|selected| *selected == name);
        budget.entry(&name.to_string_lossy(), if chosen { size } else { 0 })?;
        let end = offset
            .checked_add(stored)
            .and_then(|n| n.checked_add((512 - stored % 512) % 512))
            .filter(|end| *end <= length)
            .ok_or_else(failure)?;
        let mut hash = blake3::Hasher::new();
        if contents && chosen && sparse {
            let data = offset;
            let (mut expanded, mut read) = (0u64, 0u64);
            let fill = |hash: &mut blake3::Hasher, mut count: u64| -> io::Result<()> {
                let zeros = [0u8; 64 * 1024];
                while count != 0 {
                    budget.checkpoint(checkpoint)?;
                    let step = count.min(zeros.len() as u64) as usize;
                    hash.update(&zeros[..step]);
                    count -= step as u64;
                }
                Ok(())
            };
            sparse_map(
                file,
                &header,
                headers,
                length,
                stored,
                &mut |file, start, count| {
                    fill(&mut hash, start - expanded)?;
                    file.seek(SeekFrom::Start(data + read))?;
                    let mut remaining = count;
                    while remaining != 0 {
                        budget.checkpoint(checkpoint)?;
                        let step = remaining.min(buffer.len() as u64) as usize;
                        file.read_exact(&mut buffer[..step])?;
                        hash.update(&buffer[..step]);
                        remaining -= step as u64;
                    }
                    read += count;
                    expanded = start + count;
                    Ok(())
                },
            )?;
            fill(&mut hash, size - expanded)?;
        } else if special.is_some() {
            hash.update(&target);
        } else if contents && chosen && !directory {
            let mut remaining = size;
            while remaining != 0 {
                budget.checkpoint(checkpoint)?;
                let count = remaining.min(buffer.len() as u64) as usize;
                file.read_exact(&mut buffer[..count])?;
                hash.update(&buffer[..count]);
                remaining -= count as u64;
            }
        }
        let extras = if canonical {
            written_extras(&header, &told)?
        } else {
            None
        };
        records.push(Record {
            name,
            directory,
            size,
            mode: (number(&header[100..108])? & 0o7777) as u32,
            modified: number(&header[136..148])
                .ok()
                .and_then(|value| value.try_into().ok()),
            hash: (contents && chosen).then(|| hash.finalize()),
            special,
            replaced: itself,
            extras,
        });
        if canonical {
            let padding = (end - offset - stored) as usize;
            file.read_exact(&mut buffer[..padding])?;
            if buffer[..padding].iter().any(|byte| *byte != 0) {
                return Err(failure());
            }
        }
        offset = end;
    }
}

/// What an archive written here says of a member besides, all of it: nothing else may be there.
fn written_extras(
    header: &[u8; 512],
    records: &[(Vec<u8>, Vec<u8>)],
) -> io::Result<Option<Box<Extras>>> {
    let owners = [number(&header[108..116])?, number(&header[116..124])?];
    let names = [text(&header[265..297])?, text(&header[297..329])?];
    let told = records.iter().map(|(key, value)| (&key[..], &value[..]));
    let extras = Extras::of_tar(header, told);
    let own = |key: &[u8]| key != b"path" && key != b"linkpath";
    let others = records.iter().filter(|(key, _)| own(key)).count();
    let owned = owners != [0; 2] || names.iter().any(|name| !name.is_empty());
    if owned != extras.owner.is_some() || others != extras.records.len() {
        return Err(failure());
    }
    Ok(extras.told(&mut { usize::MAX }))
}

pub(crate) struct Verifier {
    records: Vec<Record>,
    seen: usize,
    delivered: HashSet<u64>,
    active: Option<(u64, blake3::Hasher)>,
}
impl Verifier {
    pub fn new(records: Vec<Record>) -> Self {
        Self {
            records,
            seen: 0,
            delivered: HashSet::new(),
            active: None,
        }
    }
    /// Of the files whose content is wanted.
    pub fn sizes(&self) -> impl Iterator<Item = u64> + '_ {
        let written = |record: &&Record| record.hash.is_some() && record.special.is_none();
        let wanted = self.records.iter().filter(written);
        wanted.map(|record| record.size)
    }
    pub fn entry(&mut self, entry: &Entry) -> io::Result<()> {
        let expected = self.records.get(self.seen).ok_or_else(failure)?;
        if entry.id != self.seen as u64
            || relative_archive_path(&entry.name)? != expected.name
            || entry.directory != expected.directory
            || entry.size != expected.size
            || entry.special != expected.special
            || entry.mode != expected.mode
            || entry.modified.map(|time| (time.seconds, time.nanos))
                != expected.modified.map(|time| (time, 0))
            || entry.created.is_some()
            || entry.accessed.is_some()
        {
            return Err(failure());
        }
        self.seen += 1;
        Ok(())
    }
    pub fn begin(&mut self, id: u64) -> io::Result<()> {
        let record = self.records.get(id as usize).ok_or_else(failure)?;
        if self.active.is_some() || !self.delivered.insert(id) || record.hash.is_none() {
            return Err(failure());
        }
        self.active = Some((id, blake3::Hasher::new()));
        Ok(())
    }
    pub fn chunk(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        let (active, hash) = self.active.as_mut().ok_or_else(failure)?;
        if *active != id {
            return Err(failure());
        }
        hash.update(bytes);
        Ok(())
    }
    pub fn end(&mut self, id: u64) -> io::Result<()> {
        let (active, hash) = self.active.take().ok_or_else(failure)?;
        let record = self.records.get(id as usize).ok_or_else(failure)?;
        if active != id
            || record
                .hash
                .is_some_and(|expected| hash.finalize() != expected)
        {
            return Err(failure());
        }
        Ok(())
    }
    pub fn finish(&self) -> io::Result<()> {
        if self.active.is_some()
            || self.seen != self.records.len()
            || self.records.iter().enumerate().any(|(index, record)| {
                (record.hash.is_some()) && !self.delivered.contains(&(index as u64))
            })
        {
            return Err(failure());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tar_fidelity/tests/verification.rs"]
mod tests;
