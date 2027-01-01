//! The volumes of a split RAR, served to the confined broker as sources 0, 1, 2…, and the
//! set's listing, which the broker sends as a manifest: no worker sees more than its reads.
#[cfg(not(test))]
use super::archive_unchanged::Unchanged;
use super::path_parents::HeldParents;
#[cfg(not(test))]
use crate::models::{CommandError, FileEntry};
use crate::platform::platform;
use crate::utils::archive_io_protocol::{invalid, Frame, Message, MAX_BLOCK};
#[cfg(not(test))]
use crate::utils::archive_io_protocol::{Control, Format, Operation};
#[cfg(not(test))]
use crate::utils::archive_limits::ArchiveLimits;
#[cfg(not(test))]
use crate::utils::archive_links::{listed, settle, MAX_TARGET, MAX_TARGETS};
#[cfg(not(test))]
use crate::utils::archive_security::relative_archive_path;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
#[cfg(not(test))]
use std::sync::Arc;

pub(crate) struct VolumeFiles {
    files: Vec<(File, u64)>,
}

impl VolumeFiles {
    /// `source` opened at `path`; a volume of a set brings every volume, opened under
    /// their held folder, the first one first. `path`'s volume stays `source`, the file
    /// the caller checked: reopening it by name could read a replacement.
    pub(crate) fn open(path: &Path, source: File) -> io::Result<Self> {
        let volumes = crate::utils::archive_volumes::rar_volumes(path);
        if volumes.len() < 2 {
            let size = source.metadata()?.len();
            return Ok(Self {
                files: vec![(source, size)],
            });
        }
        let parents = HeldParents::new(path)?;
        let mut source = Some(source);
        let files = volumes
            .iter()
            .map(|volume| {
                let file = match source.take_if(|_| volume == path) {
                    Some(file) => file,
                    None => {
                        platform().open_archive_source(&parents.resolved_path(volume)?, false)?
                    }
                };
                let size = file.metadata()?.len();
                if size == 0 {
                    return Err(invalid());
                }
                Ok((file, size))
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self { files })
    }

    pub(crate) fn first(&self) -> &File {
        &self.files[0].0
    }

    pub(crate) fn first_size(&self) -> u64 {
        self.files[0].1
    }

    /// Sizes of the volumes after the first, as `Operation::Decode::volumes` carries them.
    pub(crate) fn later_sizes(&self) -> Vec<u64> {
        self.files[1..].iter().map(|(_, size)| *size).collect()
    }

    /// Tells after a wait whether the volumes, one of which is `path`, are still the same.
    #[cfg(not(test))]
    pub(crate) fn unchanged(&self, path: &Path) -> io::Result<Unchanged> {
        Unchanged::since_now(path, self.files.iter().map(|(file, _)| file))
    }

    /// The bytes a `Read` frame asks for, inside the volume it names.
    pub(crate) fn serve(&mut self, source: u64, offset: u64, length: u32) -> io::Result<Frame> {
        let (file, size) = self
            .files
            .get_mut(usize::try_from(source).map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
        if length == 0
            || length as usize > MAX_BLOCK
            || offset
                .checked_add(length as u64)
                .is_none_or(|end| end > *size)
        {
            return Err(invalid());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0; length as usize];
        file.read_exact(&mut data)?;
        Ok(Frame::data(Message::Bytes { source, offset }, data))
    }
}

#[cfg(not(test))]
fn ack() -> Frame {
    Frame::new(Message::Ack {
        pause: false,
        turbo: false,
    })
}

/// Every member of a RAR set, for navigation and search, decoded by no one: the broker
/// parses each volume's headers and sends the merged manifest.
#[cfg(not(test))]
pub(crate) fn index_rar_set(
    path: &Path,
    secret: Option<&crate::utils::archive_password::ArchiveSecret>,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let parents = HeldParents::new(path)?;
    let source = platform().open_archive_source(&parents.resolved_path(path)?, false)?;
    let mut files = VolumeFiles::open(path, source)?;
    let limits = super::archive_io::limits(ArchiveLimits::LISTING);
    let operation = Operation::Decode {
        format: Format::Rar,
        source_size: files.first_size(),
        selected: None,
        stream_name: None,
        password: secret.cloned(),
        volumes: files.later_sizes(),
        manifest_only: true,
        repeats: false,
        last_names: false,
        skips: false,
        extras: false,
        limits,
    };
    let origin = Arc::new(path.to_path_buf());
    let mut entries: Vec<FileEntry> = Vec::new();
    // The links, sent once the members are known, with the target their header gives.
    let mut kinds = Vec::new();
    let mut target = Vec::new();
    let mut targets = 0;
    let controls = || {
        Ok(Control {
            cancelled: checkpoint().is_err(),
            ..Control::default()
        })
    };
    platform()
        .run_archive_io_worker(operation, true, &controls, &mut |frame| {
            frame.validate()?;
            match frame.message {
                Message::Read {
                    source,
                    offset,
                    length,
                } => files.serve(source, offset, length),
                Message::Entry { entry } => {
                    if entries.len() as u64 >= limits.entries {
                        return Err(invalid());
                    }
                    let relative = relative_archive_path(&entry.name).map_err(io::Error::other)?;
                    let name = relative
                        .file_name()
                        .ok_or_else(invalid)?
                        .to_string_lossy()
                        .into_owned();
                    let modified = match entry.modified {
                        Some(time) => time
                            .system()?
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |time| time.as_millis() as u64),
                        None => 0,
                    };
                    kinds.push(entry.special);
                    entries.push(FileEntry {
                        archive_path: Some(origin.clone()),
                        name,
                        path: origin.join(&relative).to_string_lossy().into_owned(),
                        is_dir: entry.directory,
                        size: if entry.directory { 0 } else { entry.size },
                        modified,
                        archive_member: entry.special.map(|kind| listed(kind, None)),
                        ..FileEntry::default()
                    });
                    Ok(ack())
                }
                Message::Begin { .. } => {
                    target.clear();
                    Ok(ack())
                }
                Message::Chunk { .. } => {
                    targets += frame.data.len();
                    if targets > MAX_TARGETS || target.len() + frame.data.len() > MAX_TARGET {
                        return Err(invalid());
                    }
                    target.extend_from_slice(&frame.data);
                    Ok(ack())
                }
                Message::End { id } => {
                    let id = usize::try_from(id).map_err(|_| invalid())?;
                    let kind = kinds.get(id).copied().flatten().ok_or_else(invalid)?;
                    entries[id].archive_member = Some(listed(kind, Some(&target)));
                    Ok(ack())
                }
                Message::ManifestEnd | Message::Finished => Ok(ack()),
                _ => Err(invalid()),
            }
        })
        .map_err(CommandError::from)?;
    settle(path, &mut entries);
    Ok(entries)
}

// Replacing a file another handle holds open is refused on Windows.
#[cfg(all(test, unix))]
#[path = "archive_volumes/tests/source.rs"]
mod tests;
