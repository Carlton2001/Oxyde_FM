#[cfg(test)]
use crate::platform::platform;
#[cfg(test)]
use crate::systems::path_parents::HeldParents;
#[cfg(test)]
use crate::{
    models::{CommandError, FileEntry},
    utils::{archive::ArchiveFormat, archive_limits::ArchiveLimits},
};
pub(super) use oxyde_archive_codec::commands::archive_metadata::indexed_file;
#[cfg(test)]
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
#[cfg(test)]
pub(super) fn indexed_files(
    path: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    indexed_with_limits(path, ArchiveLimits::LISTING, checkpoint)
}

#[cfg(test)]
fn indexed_with_limits(
    path: &Path,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Vec<FileEntry>, CommandError> {
    let parents = HeldParents::new(path)?;
    let resolved = parents.resolved_path(path)?;
    let file = platform().open_archive_source(&resolved, false)?;
    indexed_file(
        path,
        file,
        crate::utils::archive_password::for_archive(path).as_ref(),
        limits,
        checkpoint,
    )
}

#[cfg(test)]
#[path = "archive_metadata/tests/streams.rs"]
mod stream_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    use std::{cell::Cell, io::Write, time::Duration};

    const EXTENSIONS: [&str; 6] = ["zip", "tar", "tar.gz", "tar.xz", "tar.zst", "tar.bz2"];

    fn fixture(path: &Path, names: &[&str], payload: &[u8]) {
        if path.extension().is_some_and(|extension| extension == "zip") {
            let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
            let options = zip::write::SimpleFileOptions::default().last_modified_time(
                // 2009-02-13 23:31:30 UTC, as a local DOS date.
                crate::commands::archive_io_codec::zip_time::to_zip(Some(
                    crate::utils::archive_io_protocol::Timestamp {
                        seconds: 1_234_567_890,
                        nanos: 0,
                    },
                ))
                .unwrap(),
            );
            for name in names {
                if name.ends_with('/') {
                    writer.add_directory(*name, options).unwrap();
                } else {
                    writer.start_file(*name, options).unwrap();
                    writer.write_all(payload).unwrap();
                }
            }
            writer.finish().unwrap();
            return;
        }
        let mut builder = tar::Builder::new(Vec::new());
        for name in names {
            let mut header = tar::Header::new_gnu();
            header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
            let directory = name.ends_with('/');
            header.set_entry_type(if directory {
                tar::EntryType::Directory
            } else {
                tar::EntryType::Regular
            });
            header.set_mode(0o644);
            header.set_size(if directory { 0 } else { payload.len() as u64 });
            header.set_mtime(1_234_567_890);
            header.set_cksum();
            builder
                .append(&header, if directory { &[][..] } else { payload })
                .unwrap();
        }
        write_tar(path, &builder.into_inner().unwrap());
    }

    fn write_tar(path: &Path, bytes: &[u8]) {
        let mut output = Vec::new();
        match ArchiveFormat::from_path(path).unwrap() {
            ArchiveFormat::Tar => output.extend_from_slice(bytes),
            ArchiveFormat::TarZst => output = zstd::stream::encode_all(bytes, 1).unwrap(),
            format => {
                let mut encoder: Box<dyn Read + '_> = match format {
                    ArchiveFormat::TarGz => Box::new(flate2::read::GzEncoder::new(
                        bytes,
                        flate2::Compression::fast(),
                    )),
                    ArchiveFormat::TarXz => Box::new(std::io::Cursor::new({
                        let mut xz = lzma_rust2::XzWriter::new(
                            Vec::new(),
                            lzma_rust2::XzOptions::with_preset(1),
                        )
                        .unwrap();
                        std::io::Write::write_all(&mut xz, bytes).unwrap();
                        xz.finish().unwrap()
                    })),
                    ArchiveFormat::TarBz2 => Box::new(bzip2::read::BzEncoder::new(
                        bytes,
                        bzip2::Compression::fast(),
                    )),
                    _ => panic!("unsupported fixture"),
                };
                encoder.read_to_end(&mut output).unwrap();
            }
        }
        std::fs::write(path, output).unwrap();
    }

    fn marker(error: CommandError) -> ArchiveLimitFailure {
        ArchiveLimitFailure::from_message(&error.to_string()).unwrap()
    }

    #[test]
    fn metadata_limits_preserve_entry_depth_and_deadline_markers() {
        let temp = tempfile::tempdir().unwrap();
        for extension in EXTENSIONS {
            let path = temp.path().join(format!("limits.{extension}"));
            fixture(&path, &["one.txt", "nested/two.txt"], b"safe");
            for (limits, kind, limit) in [
                (
                    ArchiveLimits {
                        max_entries: 1,
                        ..ArchiveLimits::LISTING
                    },
                    ArchiveLimitKind::Entries,
                    1,
                ),
                (
                    ArchiveLimits {
                        max_depth: 1,
                        ..ArchiveLimits::LISTING
                    },
                    ArchiveLimitKind::Depth,
                    1,
                ),
                (
                    ArchiveLimits {
                        max_duration: Duration::ZERO,
                        ..ArchiveLimits::LISTING
                    },
                    ArchiveLimitKind::Seconds,
                    0,
                ),
            ] {
                assert_eq!(
                    marker(indexed_with_limits(&path, limits, &|| Ok(())).unwrap_err()),
                    ArchiveLimitFailure { kind, limit },
                    "{extension}"
                );
            }
        }
    }

    #[test]
    fn metadata_reader_cancellation_is_terminal_during_parsing() {
        let temp = tempfile::tempdir().unwrap();
        for extension in EXTENSIONS {
            let path = temp.path().join(format!("cancel.{extension}"));
            fixture(&path, &["one.txt", "two.txt"], b"safe");
            let calls = Cell::new(0);
            let result = indexed_files(&path, &|| {
                calls.set(calls.get() + 1);
                if calls.get() == 4 {
                    Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "metadata cancelled once",
                    ))
                } else {
                    Ok(())
                }
            });
            assert!(
                result.is_err(),
                "{extension} swallowed cancellation after {} calls",
                calls.get()
            );
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("metadata cancelled once"),
                "{extension}"
            );
            assert_eq!(calls.get(), 4, "{extension} retried cancellation");
        }
    }

    #[test]
    fn metadata_compressed_tar_payload_traversal_is_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let limits = ArchiveLimits {
            max_bytes: 0,
            max_entries: 4,
            ..ArchiveLimits::LISTING
        };
        for extension in &EXTENSIONS[1..] {
            let path = temp.path().join(format!("bytes.{extension}"));
            fixture(&path, &["large.txt"], &vec![b'a'; 20_000]);
            let result = indexed_with_limits(&path, limits, &|| Ok(()));
            if *extension == "tar" {
                // Seeking over valid payloads does not consume a decoded-byte budget.
                assert_eq!(result.unwrap()[0].size, 20_000);
            } else {
                assert_eq!(
                    marker(result.unwrap_err()),
                    ArchiveLimitFailure {
                        kind: ArchiveLimitKind::Decoded,
                        limit: 4 * 4096
                    },
                    "{extension}"
                );
            }
        }
    }

    #[test]
    fn metadata_truncated_tar_does_not_return_a_partial_index() {
        let temp = tempfile::tempdir().unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_path("missing.txt").unwrap();
        header.set_size(4096);
        header.set_mode(0o644);
        header.set_mtime(123);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        for extension in &EXTENSIONS[1..] {
            let path = temp.path().join(format!("truncated.{extension}"));
            write_tar(&path, header.as_bytes());
            assert!(
                indexed_files(&path, &|| Ok(())).is_err(),
                "{extension} accepted missing payload"
            );
        }
    }

    #[test]
    fn metadata_navigation_normalizes_paths_and_retains_dates_sizes_and_empty_files() {
        let temp = tempfile::tempdir().unwrap();
        for extension in EXTENSIONS {
            let path = temp.path().join(format!("valid.{extension}"));
            fixture(&path, &["./", "folder/", "folder\\Été.txt"], b"safe");
            let index = indexed_files(&path, &|| Ok(())).unwrap();
            assert_eq!(index.len(), 2, "{extension}");
            let file = index.iter().find(|entry| !entry.is_dir).unwrap();
            assert_eq!(Path::new(&file.path), path.join("folder/Été.txt"));
            assert_eq!(file.size, 4);
            assert_eq!(file.modified, 1_234_567_890_000);
            let listing = super::super::archive::list_archive_contents(
                path.to_string_lossy().into_owned(),
                ".\\folder\\".into(),
            )
            .unwrap();
            assert_eq!(listing.len(), 1);
            assert_eq!(listing[0].name, "Été.txt");
            fixture(&path, &["empty.txt"], b"");
            assert_eq!(indexed_files(&path, &|| Ok(())).unwrap()[0].size, 0);
        }
    }
}
