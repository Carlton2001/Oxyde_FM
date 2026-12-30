//! Disk-backed ISO extraction fixtures use the same validated streams as the worker.
use oxyde_archive_codec::commands::archive_iso_open::list_iso_file;
use oxyde_archive_codec::commands::archive_iso_open::stream_iso;

use crate::models::{CommandError, FileEntry};
use crate::platform::platform;
use crate::systems::path_parents::HeldParents;
use crate::utils::{
    archive_limits::{ArchiveBudget, ArchiveLimits},
    archive_security::{relative_archive_path, ExtractionRoot},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

fn copy_extents(input: &mut dyn Read, output: &mut File, budget: &ArchiveBudget) -> io::Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        budget.charge_written(count)?;
        output.write_all(&buffer[..count])?;
    }
}

fn list_iso(archive: &Path, internal: &str) -> Result<Vec<FileEntry>, CommandError> {
    crate::utils::archive_security::with_archive_source(archive, Some(internal), |file| {
        list_iso_file(archive, file, internal)
    })
}
pub(super) fn extract_iso(
    file: File,
    root: &ExtractionRoot,
    provenance: Option<&[u8]>,
    checkpoint: &dyn Fn() -> io::Result<()>,
    budget: &ArchiveBudget,
) -> Result<(), CommandError> {
    stream_iso(
        &file,
        file.metadata()?.len(),
        None,
        budget,
        checkpoint,
        &mut |entry, input| {
            budget.checkpoint(checkpoint)?;
            let Some(input) = input else { return Ok(()) };
            let destination = root.destination(&entry.name, entry.directory)?;
            if !entry.directory {
                let mut output = platform().create_archive_file(&destination.path)?;
                copy_extents(input, &mut output, budget)?;
                if let Some(data) = provenance {
                    platform().write_file_provenance(&destination.path, data)?;
                }
            }
            Ok(())
        },
        &mut || Ok(()),
    )
}

pub(crate) fn extract_iso_file_for_open(
    archive: &Path,
    internal: &str,
    target: &Path,
    limits: ArchiveLimits,
) -> Result<PathBuf, CommandError> {
    extract_with_checkpoint(archive, internal, target, limits, &|| Ok(()))
}

fn extract_with_checkpoint(
    archive: &Path,
    internal: &str,
    target: &Path,
    limits: ArchiveLimits,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<PathBuf, CommandError> {
    let requested = relative_archive_path(internal)?;
    if requested.as_os_str().is_empty() {
        return Err(invalid("Archive item is not a file").into());
    }
    let parents = HeldParents::new(archive)?;
    let archive = parents.resolved_path(archive)?;
    let file = platform().open_archive_source(&archive, false)?;
    let budget = ArchiveBudget::new(limits);
    let mut output_path = None;
    stream_iso(
        &file,
        file.metadata()?.len(),
        Some(&requested),
        &budget,
        checkpoint,
        &mut |_, input| {
            let Some(input) = input else { return Ok(()) };
            budget.checkpoint(checkpoint)?;
            let provenance = platform().read_file_provenance(&archive)?;
            let root = ExtractionRoot::new(target)?;
            let basename = requested
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| invalid("Archive item is not a file"))?;
            let destination = root.destination(basename, false)?;
            let mut output = platform().create_archive_file(&destination.path)?;
            copy_extents(input, &mut output, &budget)?;
            if let Some(data) = provenance {
                platform().write_file_provenance(&destination.path, &data)?;
            }
            output_path = Some(destination.path);
            Ok(())
        },
        &mut || Ok(()),
    )?;
    output_path.ok_or_else(|| invalid("Archive file not found").into())
}

#[path = "archive_iso_open/tests/udf.rs"]
mod udf_tests;

#[path = "archive_iso_open/tests/joliet.rs"]
mod joliet_tests;

#[path = "archive_iso_open/tests/rock_ridge.rs"]
mod rock_ridge_tests;

mod tests {
    use super::*;
    use crate::commands::archive::test_iso_image;
    use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    use std::fs;

    fn limits() -> ArchiveLimits {
        ArchiveLimits {
            max_bytes: 4,
            max_entries: 16,
            // The decoded stream bound follows the output one, as when extracting.
            max_decoded: None,
            ..ArchiveLimits::OPEN_FILE
        }
    }

    fn entries(bytes: &[u8], sector: usize) -> Vec<usize> {
        let mut offsets = Vec::new();
        let mut offset = sector * 2048;
        while bytes[offset] != 0 {
            offsets.push(offset);
            offset += bytes[offset] as usize;
        }
        offsets
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("disc.iso");
        test_iso_image(&archive);
        (folder, archive)
    }

    fn assert_invalid_all_routes(archive: &Path) {
        assert!(list_iso(archive, "").is_err());
        let full = tempfile::tempdir().unwrap();
        let budget = ArchiveBudget::new(ArchiveLimits::EXTRACTION);
        assert!(extract_iso(
            File::open(archive).unwrap(),
            &ExtractionRoot::new(full.path()).unwrap(),
            None,
            &|| Ok(()),
            &budget,
        )
        .is_err());
        assert_eq!(fs::read_dir(full.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_listing_shows_the_date_of_each_file() {
        let (_folder, archive) = fixture();
        let mut bytes = fs::read(&archive).unwrap();
        let record = entries(&bytes, 20)[3];
        bytes[record + 18..record + 25].copy_from_slice(&[109, 2, 14, 0, 31, 30, 4]);
        fs::write(&archive, bytes).unwrap();
        let listed = list_iso(&archive, "").unwrap();
        let dates: Vec<_> = listed
            .iter()
            .map(|entry| (entry.name.as_str(), entry.modified))
            .collect();
        assert!(
            dates.contains(&("ROOT.TXT", 1_234_567_890_000)),
            "{dates:?}"
        );
    }

    #[test]
    fn retrying_iso_header_read_does_not_swallow_a_checkpoint_cancellation() {
        let (_folder, archive) = fixture();
        let target = tempfile::tempdir().unwrap();
        let calls = std::cell::Cell::new(0);
        let error = extract_with_checkpoint(&archive, "ROOT.TXT", target.path(), limits(), &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "cancelled in ISO header",
                ))
            } else {
                Ok(())
            }
        })
        .expect_err("ISO preparation continued after cancellation");
        assert!(error.to_string().contains("cancelled in ISO header"));
        assert_eq!(calls.get(), 2);
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn targeted_iso_open_reads_only_selected_extents_and_preserves_external_names() {
        for extension in ["iso", "ISO", "img"] {
            let (folder, initial) = fixture();
            let archive = folder.path().join(format!("disc.{extension}"));
            if archive != initial {
                fs::rename(initial, &archive).unwrap();
            }
            let mut bytes = fs::read(&archive).unwrap();
            let other = entries(&bytes, 20)[3];
            let large = 2 * 1024 * 1024u32;
            bytes[other + 10..other + 14].copy_from_slice(&large.to_le_bytes());
            bytes[other + 14..other + 18].copy_from_slice(&large.to_be_bytes());
            bytes.resize(22 * 2048 + large as usize, 0);
            // The selected nested entry is unchanged, despite the huge neighbor.
            bytes[23 * 2048..23 * 2048 + 11].copy_from_slice(b"ISO content");
            fs::write(&archive, bytes).unwrap();
            let target = tempfile::tempdir().unwrap();
            let allowance = ArchiveLimits {
                max_bytes: 11,
                ..limits()
            };
            let selected =
                extract_iso_file_for_open(&archive, "DOCS\\README.TXT", target.path(), allowance)
                    .unwrap();
            assert_eq!(selected, target.path().join("README.TXT"));
            assert_eq!(fs::read(selected).unwrap(), b"ISO content");
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
            let refused = tempfile::tempdir().unwrap();
            let error = extract_iso_file_for_open(&archive, "ROOT.TXT", refused.path(), allowance)
                .unwrap_err();
            assert_eq!(
                ArchiveLimitFailure::from_message(&error.to_string())
                    .unwrap()
                    .kind,
                ArchiveLimitKind::Bytes
            );
            assert_eq!(fs::read_dir(refused.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn targeted_iso_open_validates_late_unsafe_names_and_ambiguous_versions_before_output() {
        for name in [
            b"C:BADTXT;1".as_slice(),
            b"../BAD.TXT",
            b"NUL.TXT;1 ",
            b"ROOT.TXT;2",
            b"BAD\\XTXT;1",
        ] {
            // Windows naming rules only apply on Windows.
            if !cfg!(windows) && matches!(name, b"C:BADTXT;1" | b"NUL.TXT;1 ") {
                continue;
            }
            let (_folder, archive) = fixture();
            let mut bytes = fs::read(&archive).unwrap();
            let record = entries(&bytes, 20)[3];
            let duplicate = bytes[record..record + bytes[record] as usize].to_vec();
            let after = record + duplicate.len();
            bytes[after..after + duplicate.len()].copy_from_slice(&duplicate);
            assert_eq!(name.len(), 10);
            bytes[after + 33..after + 43].copy_from_slice(name);
            fs::write(&archive, bytes).unwrap();
            let target = tempfile::tempdir().unwrap();
            assert!(
                extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).is_err()
            );
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
            assert_invalid_all_routes(&archive);
        }
    }

    #[test]
    fn targeted_iso_open_refuses_corrupt_records_cycles_and_truncated_ranges() {
        for variant in 0..8 {
            let (_folder, archive) = fixture();
            let mut bytes = fs::read(&archive).unwrap();
            let directory = entries(&bytes, 20)[2];
            let file = entries(&bytes, 20)[3];
            match variant {
                0 => bytes[file + 32] = 255, // Identifier exceeds its record.
                1 => bytes[file] = 20,
                2 => {
                    // Root is revisited via a directory entry.
                    bytes[directory + 2..directory + 6].copy_from_slice(&20u32.to_le_bytes());
                    bytes[directory + 6..directory + 10].copy_from_slice(&20u32.to_be_bytes());
                }
                3 => bytes.truncate(23 * 2048 + 2),
                4 => bytes[file + 14] ^= 1, // Mixed-endian size disagrees.
                5 => bytes[file + 25] |= 128, // Missing next extent.
                6 => bytes[16 * 2048 + 128..16 * 2048 + 132].fill(0),
                7 => bytes[file + 26] = 1, // Unsupported interleaving.
                _ => unreachable!(),
            }
            fs::write(&archive, bytes).unwrap();
            let target = tempfile::tempdir().unwrap();
            assert!(
                extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).is_err(),
                "variant {variant}"
            );
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
            assert_invalid_all_routes(&archive);
        }
    }

    #[test]
    fn targeted_iso_open_preserves_multi_extent_order_and_bounds_its_total() {
        let (_folder, archive) = fixture();
        let mut bytes = fs::read(&archive).unwrap();
        let first = entries(&bytes, 20)[3];
        let mut next = bytes[first..first + bytes[first] as usize].to_vec();
        bytes[first + 25] |= 128;
        next[2..6].copy_from_slice(&24u32.to_le_bytes());
        next[6..10].copy_from_slice(&24u32.to_be_bytes());
        let offset = first + next.len();
        bytes[offset..offset + next.len()].copy_from_slice(&next);
        bytes[24 * 2048..24 * 2048 + 4].copy_from_slice(b"tail");
        fs::write(&archive, bytes).unwrap();
        let target = tempfile::tempdir().unwrap();
        let output = extract_iso_file_for_open(
            &archive,
            "ROOT.TXT",
            target.path(),
            ArchiveLimits {
                max_bytes: 8,
                ..limits()
            },
        )
        .unwrap();
        assert_eq!(fs::read(output).unwrap(), b"roottail");
        let listed = list_iso(&archive, "").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(
            listed
                .iter()
                .find(|entry| entry.name == "ROOT.TXT")
                .unwrap()
                .size,
            8
        );
        let full = tempfile::tempdir().unwrap();
        let budget = ArchiveBudget::new(ArchiveLimits::EXTRACTION);
        extract_iso(
            File::open(&archive).unwrap(),
            &ExtractionRoot::new(full.path()).unwrap(),
            None,
            &|| Ok(()),
            &budget,
        )
        .unwrap();
        assert_eq!(fs::read(full.path().join("ROOT.TXT")).unwrap(), b"roottail");
        assert_eq!(
            fs::read(full.path().join("DOCS/README.TXT")).unwrap(),
            b"ISO content"
        );
        let refused = tempfile::tempdir().unwrap();
        let error =
            extract_iso_file_for_open(&archive, "ROOT.TXT", refused.path(), limits()).unwrap_err();
        assert_eq!(
            ArchiveLimitFailure::from_message(&error.to_string())
                .unwrap()
                .kind,
            ArchiveLimitKind::Bytes
        );
        assert_eq!(fs::read_dir(refused.path()).unwrap().count(), 0);
    }

    #[test]
    fn targeted_iso_open_keeps_count_depth_and_deadline_errors_structured() {
        let (_folder, archive) = fixture();
        for (allowance, kind) in [
            (
                ArchiveLimits {
                    max_entries: 1,
                    ..limits()
                },
                ArchiveLimitKind::Entries,
            ),
            (
                ArchiveLimits {
                    max_depth: 1,
                    ..limits()
                },
                ArchiveLimitKind::Depth,
            ),
            (
                ArchiveLimits {
                    max_duration: std::time::Duration::ZERO,
                    ..limits()
                },
                ArchiveLimitKind::Seconds,
            ),
        ] {
            let target = tempfile::tempdir().unwrap();
            let error = extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), allowance)
                .unwrap_err();
            assert_eq!(
                ArchiveLimitFailure::from_message(&error.to_string())
                    .unwrap()
                    .kind,
                kind
            );
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        }
        let target = tempfile::tempdir().unwrap();
        let error = extract_with_checkpoint(&archive, "ROOT.TXT", target.path(), limits(), &|| {
            Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
        })
        .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn full_iso_preflight_keeps_limit_errors_structured_and_creates_no_entries() {
        let (_folder, archive) = fixture();
        for (allowance, kind) in [
            (
                ArchiveLimits {
                    max_bytes: 14,
                    ..ArchiveLimits::EXTRACTION
                },
                ArchiveLimitKind::Bytes,
            ),
            (
                ArchiveLimits {
                    max_entries: 2,
                    ..ArchiveLimits::EXTRACTION
                },
                ArchiveLimitKind::Entries,
            ),
            (
                ArchiveLimits {
                    max_depth: 1,
                    ..ArchiveLimits::EXTRACTION
                },
                ArchiveLimitKind::Depth,
            ),
            (
                ArchiveLimits {
                    max_duration: std::time::Duration::ZERO,
                    ..ArchiveLimits::EXTRACTION
                },
                ArchiveLimitKind::Seconds,
            ),
        ] {
            let target = tempfile::tempdir().unwrap();
            let budget = ArchiveBudget::new(allowance);
            let error = extract_iso(
                File::open(&archive).unwrap(),
                &ExtractionRoot::new(target.path()).unwrap(),
                None,
                &|| Ok(()),
                &budget,
            )
            .unwrap_err();
            assert_eq!(
                ArchiveLimitFailure::from_message(&error.to_string())
                    .unwrap()
                    .kind,
                kind
            );
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn full_iso_extracts_the_opened_source_and_preserves_provenance_and_existing_files() {
        let (folder, archive) = fixture();
        let source = File::open(&archive).unwrap();
        fs::rename(&archive, folder.path().join("original.iso")).unwrap();
        fs::write(&archive, b"replacement must not be read").unwrap();
        let target = tempfile::tempdir().unwrap();
        let budget = ArchiveBudget::new(ArchiveLimits::EXTRACTION);
        let provenance = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        extract_iso(
            source,
            &ExtractionRoot::new(target.path()).unwrap(),
            Some(provenance),
            &|| Ok(()),
            &budget,
        )
        .unwrap();
        assert_eq!(fs::read(target.path().join("ROOT.TXT")).unwrap(), b"root");
        assert_eq!(
            fs::read(target.path().join("DOCS/README.TXT")).unwrap(),
            b"ISO content"
        );
        #[cfg(target_os = "windows")]
        assert_eq!(
            platform()
                .read_file_provenance(&target.path().join("DOCS/README.TXT"))
                .unwrap()
                .as_deref(),
            Some(provenance.as_slice())
        );
        let budget = ArchiveBudget::new(ArchiveLimits::EXTRACTION);
        assert!(extract_iso(
            File::open(folder.path().join("original.iso")).unwrap(),
            &ExtractionRoot::new(target.path()).unwrap(),
            None,
            &|| Ok(()),
            &budget,
        )
        .is_err());
        assert_eq!(fs::read(target.path().join("ROOT.TXT")).unwrap(), b"root");
        assert_eq!(fs::read(&archive).unwrap(), b"replacement must not be read");
    }

    #[test]
    fn targeted_iso_open_bounds_directory_padding_reads_with_a_structured_error() {
        let (_folder, archive) = fixture();
        let mut bytes = fs::read(&archive).unwrap();
        let original = bytes[20 * 2048..21 * 2048].to_vec();
        let root = 16 * 2048 + 156;
        bytes[root + 2..root + 6].copy_from_slice(&32u32.to_le_bytes());
        bytes[root + 6..root + 10].copy_from_slice(&32u32.to_be_bytes());
        let size = 1024 * 1024u32;
        bytes[root + 10..root + 14].copy_from_slice(&size.to_le_bytes());
        bytes[root + 14..root + 18].copy_from_slice(&size.to_be_bytes());
        bytes.resize(32 * 2048 + size as usize, 0);
        bytes[32 * 2048..33 * 2048].copy_from_slice(&original);
        fs::write(&archive, bytes).unwrap();
        let target = tempfile::tempdir().unwrap();
        let error =
            extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).unwrap_err();
        let failure = ArchiveLimitFailure::from_message(&error.to_string()).unwrap();
        assert_eq!(failure.kind, ArchiveLimitKind::Decoded);
        assert_eq!(failure.limit, 4 + 16 * 4096);
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn targeted_iso_open_skips_extended_attributes_before_copying_content() {
        let (_folder, archive) = fixture();
        let mut bytes = fs::read(&archive).unwrap();
        let file = entries(&bytes, 20)[3];
        bytes[file + 1] = 2;
        bytes[24 * 2048..24 * 2048 + 4].copy_from_slice(b"safe");
        fs::write(&archive, bytes).unwrap();
        let target = tempfile::tempdir().unwrap();
        let output =
            extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"safe");
    }

    #[test]
    fn targeted_iso_open_creates_an_empty_file_for_a_zero_length_extent() {
        let (_folder, archive) = fixture();
        let mut bytes = fs::read(&archive).unwrap();
        let file = entries(&bytes, 20)[3];
        bytes[file + 10..file + 18].fill(0);
        fs::write(&archive, bytes).unwrap();
        let target = tempfile::tempdir().unwrap();
        let output =
            extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).unwrap();
        assert_eq!(fs::read(output).unwrap(), b"");
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
    }

    #[test]
    fn targeted_iso_open_refuses_absent_directory_and_existing_output_selections() {
        let (_folder, archive) = fixture();
        for internal in ["DOCS", "missing.txt", "../ROOT.TXT", "C:ROOT.TXT", ""] {
            let target = tempfile::tempdir().unwrap();
            assert!(
                extract_iso_file_for_open(&archive, internal, target.path(), limits()).is_err()
            );
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        }
        let target = tempfile::tempdir().unwrap();
        let existing = target.path().join("ROOT.TXT");
        fs::write(&existing, b"foreign").unwrap();
        assert!(extract_iso_file_for_open(&archive, "ROOT.TXT", target.path(), limits()).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"foreign");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn targeted_iso_open_retains_the_source_and_internet_provenance_after_parent_retargeting() {
        use crate::platform::windows_reparse_tests::{junction, Retarget};
        use std::cell::Cell;
        let (folder, archive) = fixture();
        let chosen = folder.path().join("chosen");
        let outside = folder.path().join("outside");
        fs::create_dir(&chosen).unwrap();
        fs::create_dir(&outside).unwrap();
        let source = chosen.join("disc.iso");
        fs::rename(&archive, &source).unwrap();
        let foreign = outside.join("disc.iso");
        test_iso_image(&foreign);
        let mut bytes = fs::read(&foreign).unwrap();
        bytes[22 * 2048..22 * 2048 + 4].copy_from_slice(b"evil");
        fs::write(&foreign, &bytes).unwrap();
        let provenance = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        platform()
            .write_file_provenance(&source, provenance)
            .unwrap();
        let link = folder.path().join("link");
        let template = folder.path().join("template");
        junction(&link, &chosen);
        junction(&template, &outside);
        let target = tempfile::tempdir().unwrap();
        let retarget = Retarget::new(&link, &template);
        let attempted = Cell::new(false);
        let result = extract_with_checkpoint(
            &link.join("disc.iso"),
            "ROOT.TXT",
            target.path(),
            limits(),
            &|| {
                if !attempted.replace(true) {
                    assert!(File::options().write(true).open(&source).is_err());
                    assert!(fs::rename(&source, chosen.join("moved.iso")).is_err());
                    retarget.apply();
                }
                Ok(())
            },
        )
        .unwrap();
        assert!(attempted.get());
        assert_eq!(fs::read(&result).unwrap(), b"root");
        assert_eq!(
            platform().read_file_provenance(&result).unwrap().as_deref(),
            Some(&provenance[..])
        );
        assert_eq!(fs::read(&foreign).unwrap(), bytes);
        assert!(File::options().write(true).open(&source).is_ok());
        retarget.clear();
        drop(retarget);
        fs::remove_dir(link).unwrap();
        fs::remove_dir(template).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn targeted_iso_open_refuses_a_destination_junction_without_touching_its_target() {
        use crate::platform::windows_reparse_tests::{junction, Retarget};
        use std::cell::Cell;
        let (folder, archive) = fixture();
        let target = folder.path().join("target");
        let outside = folder.path().join("outside");
        fs::create_dir(&target).unwrap();
        fs::create_dir(&outside).unwrap();
        let witness = outside.join("ROOT.TXT");
        fs::write(&witness, b"foreign").unwrap();
        let template = folder.path().join("template");
        junction(&template, &outside);
        let retarget = Retarget::new(&target, &template);
        let changed = Cell::new(false);
        let result = extract_with_checkpoint(&archive, "ROOT.TXT", &target, limits(), &|| {
            if !changed.replace(true) {
                retarget.apply();
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(witness).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        retarget.clear();
        drop(retarget);
        fs::remove_dir(template).unwrap();
        assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    }
}
