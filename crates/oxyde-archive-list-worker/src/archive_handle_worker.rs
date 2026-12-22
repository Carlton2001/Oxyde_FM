//! Metadata parser with one inherited read-only file and three IPC handles.
use oxyde_archive_protocol::utils::archive_listing_protocol::{self, HANDLE_FLAG as FLAG};
use oxyde_archive_protocol::utils::{
    archive_limits::ArchiveLimits,
    archive_password::{self, ArchiveSecret},
    archive_security::relative_archive_path,
};
use oxyde_core::models::{error::CommandError, file_entry::FileEntry};
use oxyde_core::utils::archive::ArchiveFormat;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

fn indexed(
    path: &Path,
    file: File,
    secret: Option<&ArchiveSecret>,
) -> Result<Vec<FileEntry>, CommandError> {
    match ArchiveFormat::from_path(path) {
        Some(format)
            if matches!(
                format,
                ArchiveFormat::Zip | ArchiveFormat::Rar | ArchiveFormat::Stream(_)
            ) || format.is_tar() =>
        {
            oxyde_archive_codec::commands::archive_metadata::indexed_file(
                path,
                file,
                secret,
                ArchiveLimits::LISTING,
                &|| Ok(()),
            )
        }
        Some(ArchiveFormat::SevenZip) => {
            oxyde_archive_codec::commands::archive_seven_open::indexed_file(
                path,
                file,
                secret,
                ArchiveLimits::LISTING,
                &|| Ok(()),
            )
        }
        Some(ArchiveFormat::Iso) => {
            oxyde_archive_codec::commands::archive_iso_open::indexed_file(path, file, &|| Ok(()))
        }
        _ => Err(CommandError::ArchiveError(
            "Unsupported archive metadata format".into(),
        )),
    }
}

fn directory(
    path: &Path,
    internal: &str,
    entries: Vec<FileEntry>,
) -> Result<Vec<FileEntry>, CommandError> {
    let prefix = relative_archive_path(internal)?;
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    // A folder that the archive no longer has is an error, not an empty listing.
    let mut found = prefix.as_os_str().is_empty();
    for mut entry in entries {
        let relative = Path::new(&entry.path)
            .strip_prefix(path)
            .map_err(|_| io::Error::other("Invalid archive entry"))?;
        let Ok(relative) = relative.strip_prefix(&prefix) else {
            continue;
        };
        found = true;
        let mut parts = relative.components();
        let Some(first) = parts.next() else {
            continue;
        };
        let name = first.as_os_str().to_string_lossy().into_owned();
        if !seen.insert(name.clone()) {
            continue;
        }
        entry.is_dir |= parts.next().is_some();
        if entry.is_dir {
            entry.size = 0;
        }
        entry.path = path
            .join(&prefix)
            .join(&name)
            .to_string_lossy()
            .into_owned();
        entry.name = name;
        files.push(entry);
    }
    if !found {
        return Err(CommandError::ArchiveError(
            archive_listing_protocol::DIRECTORY_NOT_FOUND.into(),
        ));
    }
    Ok(files)
}

pub fn run_if_requested() -> bool {
    use std::os::windows::io::FromRawHandle;
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return false;
    }
    let result = (|| -> io::Result<()> {
        let mut gate = [0];
        io::stdin().read_exact(&mut gate)?;
        if gate != [0xA7] {
            return Err(io::Error::other("Invalid metadata start gate"));
        }
        let secret = archive_password::receive(&mut io::stdin())?;
        let mode = arguments
            .next()
            .ok_or_else(|| io::Error::other("Missing metadata mode"))?;
        let archive = arguments
            .next()
            .ok_or_else(|| io::Error::other("Missing logical archive path"))?;
        let internal = arguments
            .next()
            .and_then(|arg| arg.into_string().ok())
            .ok_or_else(|| io::Error::other("Missing archive directory"))?;
        if arguments.next().as_deref() != Some(std::ffi::OsStr::new("--source-handle")) {
            return Err(io::Error::other("Missing metadata source handle"));
        }
        let handle = arguments
            .next()
            .and_then(|arg| arg.into_string().ok())
            .and_then(|arg| arg.parse::<usize>().ok())
            .filter(|handle| *handle != 0 && *handle != usize::MAX)
            .ok_or_else(|| io::Error::other("Invalid metadata source handle"))?;
        if arguments.next().is_some() {
            return Err(io::Error::other("Unexpected metadata argument"));
        }
        let file = unsafe { File::from_raw_handle(handle as *mut std::ffi::c_void) };
        let path = Path::new(&archive);
        let entries = if mode == archive_listing_protocol::VERIFY_MODE {
            oxyde_archive_codec::commands::archive_verify::verify_file(path, file, secret.as_ref())
                .map(|()| Vec::new())
        } else {
            indexed(path, file, secret.as_ref())
        };
        let mut output = io::stdout().lock();
        let encoded = if mode == archive_listing_protocol::INDEX_MODE
            || mode == archive_listing_protocol::VERIFY_MODE
        {
            archive_listing_protocol::encode_index(entries, path, &mut output)
        } else if mode == archive_listing_protocol::DIRECTORY_MODE {
            archive_listing_protocol::encode(
                entries.and_then(|entries| directory(path, &internal, entries)),
                &mut output,
            )
        } else {
            return Err(io::Error::other("Invalid metadata mode"));
        };
        if let Err(error) = encoded {
            let failed = Err(CommandError::ArchiveError(error.to_string()));
            if mode == archive_listing_protocol::INDEX_MODE
                || mode == archive_listing_protocol::VERIFY_MODE
            {
                archive_listing_protocol::encode_index(failed, path, &mut output)?;
            } else {
                archive_listing_protocol::encode(failed, &mut output)?;
            }
        }
        output.flush()
    })();
    if let Err(error) = result {
        let _ = writeln!(io::stderr(), "Archive metadata worker failed: {error}");
    }
    let _ = oxyde_worker_runtime::finish_archive_worker_shutdown();
    true
}
