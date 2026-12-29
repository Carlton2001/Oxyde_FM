//! Shared 7z metadata checks and targeted decoding of the selected compression block.
use crate::models::{file_entry::FileEntry, CommandError};
use crate::utils::member_attributes;
use oxyde_archive_protocol::utils::archive_io_protocol::Special;
use oxyde_archive_protocol::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use oxyde_archive_protocol::utils::archive_links;
use oxyde_archive_protocol::utils::archive_password::ArchiveSecret;
use oxyde_archive_protocol::utils::archive_security::relative_archive_path;
use sevenz_rust2::{Archive, ArchiveEntry, Password};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn archive_error(error: sevenz_rust2::Error) -> CommandError {
    archive_error_with(error, false)
}

/// `tried`: a password was given, so a bad-password guess means a wrong one.
pub(super) fn archive_error_with(error: sevenz_rust2::Error, tried: bool) -> CommandError {
    if let Some(failure) = crate::utils::archive_codec::password::seven_failure(&error, tried) {
        return failure.into();
    }
    // sevenz's Display delegates to Debug, which erases the Display marker of
    // typed IO causes such as ArchiveLimitFailure. Keep their original text.
    CommandError::ArchiveError(match error {
        sevenz_rust2::Error::Io(error, context) => {
            if context.is_empty() {
                error.to_string()
            } else {
                format!("{context}: {error}")
            }
        }
        sevenz_rust2::Error::FileOpen(error, context) => format!("{context}: {error}"),
        sevenz_rust2::Error::MaybeBadPassword(error) => {
            format!("Possibly bad archive password: {error}")
        }
        error => error.to_string(),
    })
}

pub struct CheckedSource<'a> {
    file: File,
    budget: &'a ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
}

impl<'a> CheckedSource<'a> {
    pub fn new(
        file: File,
        budget: &'a ArchiveBudget,
        checkpoint: &'a dyn Fn() -> io::Result<()>,
    ) -> Self {
        Self {
            file,
            budget,
            checkpoint,
        }
    }
}

/// What the entry is when it is neither a file nor a folder.
pub fn special(entry: &ArchiveEntry) -> io::Result<Option<Special>> {
    // Says that a file must be deleted.
    if entry.is_anti_item {
        return Err(invalid("This type of 7z member is not supported"));
    }
    let attributes = entry
        .has_windows_attributes
        .then_some(entry.windows_attributes);
    Ok(member_attributes::special(
        member_attributes::seven_mode(attributes),
        attributes.unwrap_or(0),
        entry.is_directory(),
        entry.size(),
    ))
}

pub fn permissions(entry: &ArchiveEntry) -> u32 {
    let attributes = entry
        .has_windows_attributes
        .then_some(entry.windows_attributes);
    member_attributes::permissions(
        member_attributes::seven_mode(attributes),
        entry.is_directory(),
    )
}

/// For the callers that keep files and folders only.
pub fn validate_entry_type(entry: &ArchiveEntry) -> io::Result<()> {
    match special(entry)? {
        None => Ok(()),
        Some(_) => Err(invalid("Archive links and special files are not supported")),
    }
}

/// Names and sizes come from the header, without constructing content decoders.
pub fn indexed_file(
    archive_path: &Path,
    file: File,
    secret: Option<&ArchiveSecret>,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let budget = ArchiveBudget::new(limits);
    let mut source = CheckedSource::new(file, &budget, checkpoint);
    // Encrypted headers hide even the names: listing needs the password too.
    let password = secret.map_or_else(
        Password::empty,
        crate::utils::archive_codec::password::seven_password,
    );
    let archive = Archive::read(&mut source, &password)
        .map_err(|error| archive_error_with(error, secret.is_some()))?;
    budget.check_entry_count(archive.files.len())?;
    let mut entries = Vec::new();
    let archive_origin = std::sync::Arc::new(archive_path.to_path_buf());
    for entry in &archive.files {
        budget.checkpoint(checkpoint)?;
        budget.entry(entry.name(), 0)?;
        let special = special(entry)?;
        let relative = relative_archive_path(entry.name())?;
        if relative.as_os_str().is_empty() && entry.is_directory() {
            continue;
        }
        let name = relative
            .file_name()
            .ok_or_else(|| invalid("Invalid empty archive entry name"))?
            .to_string_lossy()
            .into_owned();
        entries.push(FileEntry {
            archive_path: Some(archive_origin.clone()),
            name,
            path: archive_path.join(relative).to_string_lossy().into_owned(),
            is_dir: entry.is_directory() && special.is_none(),
            size: if entry.is_directory() {
                0
            } else {
                entry.size()
            },
            modified: entry
                .has_last_modified_date
                .then(|| std::time::SystemTime::from(entry.last_modified_date()))
                .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|date| date.as_millis().try_into().ok())
                .unwrap_or(0),
            // The target is in the content, which a listing does not decode.
            archive_member: special.map(|kind| archive_links::listed(kind, None)),
            ..FileEntry::default()
        });
    }
    archive_links::settle(archive_path, &mut entries);
    Ok(entries)
}
impl Read for CheckedSource<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.budget.reader_checkpoint(self.checkpoint)?;
        let count = self.file.read(bytes)?;
        self.budget.check_time()?;
        Ok(count)
    }
}
impl Seek for CheckedSource<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.budget.reader_checkpoint(self.checkpoint)?;
        let position = self.file.seek(position)?;
        self.budget.check_time()?;
        Ok(position)
    }
}
