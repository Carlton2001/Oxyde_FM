//! Validated metadata for ZIP/TAR navigation and name search. No output files.
use crate::models::{file_entry::FileEntry, CommandError};
use oxyde_archive_protocol::utils::archive_io_protocol::Special;
use oxyde_archive_protocol::utils::archive_limits::{ArchiveBudget, ArchiveLimits, BudgetReader};
use oxyde_archive_protocol::utils::archive_links::{self, MAX_REPARSE};
use oxyde_archive_protocol::utils::archive_password::ArchiveSecret;
use oxyde_archive_protocol::utils::archive_security::relative_archive_path;
use oxyde_core::models::file_entry::ArchiveMember;
use oxyde_core::utils::archive::ArchiveFormat;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

struct Source<'a> {
    file: File,
    length: u64,
    budget: &'a ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
}

impl Read for Source<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.budget.reader_checkpoint(self.checkpoint)?;
        let count = self.file.read(buffer)?;
        self.budget.check_time()?;
        Ok(count)
    }
}

impl Seek for Source<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.budget.reader_checkpoint(self.checkpoint)?;
        let position = self.file.seek(position)?;
        self.budget.check_time()?;
        if position > self.length {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Truncated archive member",
            ));
        }
        Ok(position)
    }
}

// Raw TAR can skip file payloads by seeking; ZIP reads only headers.
struct IndexReader<'a>(BudgetReader<'a, Source<'a>>);

impl Read for IndexReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Seek for IndexReader<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.0.reader.seek(position)
    }
}

fn invalid(message: &str) -> CommandError {
    CommandError::ArchiveError(message.into())
}

fn member(
    archive_path: &std::sync::Arc<std::path::PathBuf>,
    name: &str,
    directory: bool,
    size: u64,
    special: Option<Box<ArchiveMember>>,
    modified: u64,
    budget: &ArchiveBudget,
) -> Result<Option<FileEntry>, CommandError> {
    budget.entry(name, 0)?;
    let relative = relative_archive_path(name)?;
    let Some(name) = relative.file_name() else {
        return if directory {
            Ok(None)
        } else {
            Err(invalid("Empty archive file name"))
        };
    };
    Ok(Some(FileEntry {
        archive_path: Some(archive_path.clone()),
        name: name.to_string_lossy().into_owned(),
        path: archive_path.join(&relative).to_string_lossy().into_owned(),
        is_dir: directory,
        size: if directory { 0 } else { size },
        modified,
        archive_member: special,
        ..FileEntry::default()
    }))
}

/// The isolated worker receives the selected read-only object, never opens a
/// document pathname, and shares the same parser and limits with local callers.
pub fn indexed_file(
    path: &Path,
    file: File,
    secret: Option<&ArchiveSecret>,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let budget = ArchiveBudget::new(limits);
    let archive_origin = std::sync::Arc::new(path.to_path_buf());
    budget.checkpoint(checkpoint)?;
    if ArchiveFormat::from_path(path) == Some(ArchiveFormat::Rar) {
        return super::archive_rar::indexed_file(path, file, secret, limits, checkpoint);
    }
    let format = ArchiveFormat::from_path(path)
        .filter(|format| {
            matches!(format, ArchiveFormat::Zip | ArchiveFormat::Stream(_)) || format.is_tar()
        })
        .ok_or_else(|| invalid("Unsupported metadata format"))?;
    let source = Source {
        length: file.metadata()?.len(),
        file,
        budget: &budget,
        checkpoint,
    };
    if format == ArchiveFormat::Zip {
        let mut archive = zip::ZipArchive::new(IndexReader(BudgetReader {
            reader: source,
            budget: &budget,
            checkpoint,
        }))
        .map_err(|error| invalid(&error.to_string()))?;
        budget.check_entry_count(archive.len())?;
        let mut files = Vec::new();
        for index in 0..archive.len() {
            budget.checkpoint(checkpoint)?;
            // Raw access validates the local header without constructing a decoder.
            let mut file = archive
                .by_index_raw(index)
                .map_err(|error| invalid(&error.to_string()))?;
            let special = match crate::utils::member_attributes::zip_special(&file) {
                Some(kind) => zip_link(&mut file, kind)?,
                None => None,
            };
            // The DOS date is local time, not UTC. To the millisecond, as an extracted
            // file's date is read back.
            let modified = super::archive_io_codec::zip_time::from_zip(&file)
                .and_then(|time| {
                    time.seconds
                        .checked_mul(1000)?
                        .checked_add(i64::from(time.nanos / 1_000_000))
                })
                .and_then(|millis| u64::try_from(millis).ok())
                .unwrap_or(0);
            if let Some(entry) = member(
                &archive_origin,
                &file.name().map_err(|error| invalid(&error.to_string()))?,
                file.is_dir() && special.is_none(),
                file.size(),
                special,
                modified,
                &budget,
            )? {
                files.push(entry);
            }
        }
        budget.checkpoint(checkpoint)?;
        archive_links::settle(path, &mut files);
        return Ok(files);
    }
    if let ArchiveFormat::Stream(codec) = format {
        // The member size is known only by decoding; the listing budget bounds it.
        let modified = source
            .file
            .metadata()?
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_millis() as u64);
        let name = oxyde_core::utils::archive::stream_member_name(path)
            .ok_or_else(|| invalid("Invalid compressed file name"))?;
        let mut decoder = BudgetReader {
            reader: crate::utils::archive_codec::decoder(codec, source)?,
            budget: &budget,
            checkpoint,
        };
        let size = io::copy(&mut decoder, &mut io::sink())?;
        let entry = member(&archive_origin, &name, false, size, None, modified, &budget)?
            .ok_or_else(|| invalid("Invalid compressed file name"))?;
        budget.checkpoint(checkpoint)?;
        return Ok(vec![entry]);
    }
    let mut files = if format == ArchiveFormat::Tar {
        let mut archive = tar::Archive::new(IndexReader(BudgetReader {
            reader: source,
            budget: &budget,
            checkpoint,
        }));
        tar_files(
            &archive_origin,
            archive.entries_with_seek()?,
            &budget,
            checkpoint,
        )?
    } else {
        let codec = format
            .tar_codec()
            .ok_or_else(|| invalid("Unsupported metadata format"))?;
        let decoder = crate::utils::archive_codec::decoder(codec, source)?;
        let mut archive = tar::Archive::new(BudgetReader {
            reader: decoder,
            budget: &budget,
            checkpoint,
        });
        tar_files(&archive_origin, archive.entries()?, &budget, checkpoint)?
    };
    budget.checkpoint(checkpoint)?;
    archive_links::settle(path, &mut files);
    Ok(files)
}

/// The target of a link, its content, when the listing can read it cheaply: Info-ZIP stores
/// it, 7-Zip deflates it. Otherwise the action that needs it reads it.
fn zip_link<R: Read>(
    file: &mut zip::read::ZipFile<'_, R>,
    kind: Special,
) -> io::Result<Option<Box<ArchiveMember>>> {
    let largest = 2 * MAX_REPARSE as u64;
    let mut content = Vec::new();
    let read = !file.encrypted() && file.compressed_size() <= largest && file.size() <= largest;
    let size = file.size();
    let target = match file.compression() {
        zip::CompressionMethod::Stored if read => {
            file.read_to_end(&mut content)?;
            Some(content.as_slice())
        }
        // A damaged target is one that cannot be read.
        zip::CompressionMethod::Deflated if read => Some(
            flate2::read::DeflateDecoder::new(file)
                .take(size)
                .read_to_end(&mut content)
                .map_or(&[][..], |_| content.as_slice()),
        ),
        _ => None,
    };
    Ok(match target {
        // Not the data of a link: a file, as its content says.
        Some(target)
            if kind == Special::WindowsLink && archive_links::reparse_target(target).is_none() =>
        {
            None
        }
        target => Some(archive_links::listed(kind, target)),
    })
}

fn tar_files<R: Read>(
    archive_path: &std::sync::Arc<std::path::PathBuf>,
    entries: tar::Entries<'_, R>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let mut files = Vec::new();
    for entry in crate::utils::tar_members::members(entries) {
        let mut entry = entry?;
        budget.checkpoint(checkpoint)?;
        use crate::utils::tar_members::{member as tar_member, Member};
        let (directory, special) = match tar_member(&mut entry)? {
            Member::Directory => (true, None),
            Member::File => (false, None),
            Member::Special(kind, target) => {
                (false, Some(archive_links::listed(kind, Some(&target))))
            }
        };
        let name = entry.path()?;
        let name = name
            .to_str()
            .ok_or_else(|| invalid("Invalid archive entry encoding"))?;
        let modified = entry
            .header()
            .mtime()?
            .checked_mul(1000)
            .ok_or_else(|| invalid("Invalid archive modification time"))?;
        if let Some(entry) = member(
            archive_path,
            name,
            directory,
            entry.size(),
            special,
            modified,
            budget,
        )? {
            files.push(entry);
        }
    }
    Ok(files)
}
