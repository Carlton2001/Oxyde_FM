//! The production archive path on Linux: codecs in confined workers, effects in the
//! parent. Unit tests compile the local codecs instead and do not prove this one.
#![cfg(target_os = "linux")]
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
};
#[path = "support/archive_conflicts.rs"]
mod archive_conflicts;
#[path = "support/archive_index.rs"]
mod archive_index;
#[path = "support/archive_links.rs"]
mod archive_links;
#[path = "support/archive_questions.rs"]
mod archive_questions;
#[path = "support/damaged_end.rs"]
mod damaged_end;
#[path = "support/iso.rs"]
mod iso;
#[path = "support/rar_sets.rs"]
mod rar_sets;
#[path = "support/test_slots.rs"]
mod test_slots;
#[path = "support/tree_handles.rs"]
mod tree_handles;
use rar_sets::rar_set;
use test_slots::slot;
// The name the scenarios shared with Windows know it by.
use confined as native;

fn confined<T>(run: impl FnOnce() -> T) -> T {
    oxyde_platform_linux::platform::fixtures::ArchiveWorkers::from_env().run(run)
}

fn operation(kind: FileOpType) -> Arc<Mutex<FileOperation>> {
    Arc::new(Mutex::new(FileOperation::new(kind, vec![], None, None)))
}

fn zip(path: &Path, name: &str, bytes: &[u8], unsafe_tail: bool) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    zip.start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(bytes).unwrap();
    if unsafe_tail {
        zip.start_file("../outside", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"evil").unwrap();
    }
    zip.finish().unwrap();
}

fn lz4(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = lz4_flex::frame::FrameEncoder::new(Vec::new());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn lzma(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = lzma_rust2::LzmaWriter::new_use_header(
        Vec::new(),
        &lzma_rust2::LzmaOptions::with_preset(1),
        None,
    )
    .unwrap();
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

/// One compressed file per codec, holding `content`.
fn streams(content: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(content).unwrap();
    let mut xz =
        lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
    xz.write_all(content).unwrap();
    let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    bz.write_all(content).unwrap();
    vec![
        ("gz", gz.finish().unwrap()),
        ("xz", xz.finish().unwrap()),
        ("bz2", bz.finish().unwrap()),
        ("zst", zstd::stream::encode_all(content, 1).unwrap()),
        ("lz4", lz4(content)),
        ("lzma", lzma(content)),
    ]
}

fn fixtures(root: &Path) -> Vec<(PathBuf, &'static str, &'static [u8])> {
    let path = root.join("source.zip");
    zip(&path, "docs/école.txt", b"safe", false);
    let mut fixtures = vec![(path, "docs/école.txt", &b"safe"[..])];
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(4);
    header.set_mode(0o644);
    header.set_mtime(1234567890);
    header.set_cksum();
    tar.append_data(&mut header, "docs/école.txt", &b"safe"[..])
        .unwrap();
    let tar = tar.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&tar).unwrap();
    let mut xz =
        lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
    xz.write_all(&tar).unwrap();
    let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    bz.write_all(&tar).unwrap();
    let zst = zstd::stream::encode_all(&tar[..], 1).unwrap();
    let lz4 = lz4(&tar);
    let lzma = lzma(&tar);
    for (extension, data) in [
        ("tar", tar),
        ("tar.gz", gz.finish().unwrap()),
        ("tar.xz", xz.finish().unwrap()),
        ("tar.bz2", bz.finish().unwrap()),
        ("tar.zst", zst),
        ("tar.lz4", lz4),
        ("tar.lzma", lzma),
    ] {
        let path = root.join(format!("source.{extension}"));
        fs::write(&path, data).unwrap();
        fixtures.push((path, "docs/école.txt", b"safe"));
    }
    let path = root.join("source.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("docs/école.txt"),
            Some(std::io::Cursor::new(b"safe")),
        )
        .unwrap();
    writer.finish().unwrap();
    fixtures.push((path, "docs/école.txt", b"safe"));
    let path = root.join("source.iso");
    iso::iso_fixture(&path);
    fixtures.push((path, "DOCS/README.TXT", b"ISO content"));
    fixtures
}

#[test]
fn every_family_extracts_through_the_worker_and_keeps_its_source() {
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        for (index, (source, name, expected)) in fixtures(temp.path()).into_iter().enumerate() {
            let before = fs::read(&source).unwrap();
            let target = temp.path().join(format!("output-{index}"));
            let op = operation(FileOpType::Extract);
            FileOperationManager::perform_extract(&op, vec![source.clone()], Some(target.clone()))
                .unwrap();
            assert_eq!(fs::read(target.join(name)).unwrap(), expected, "{source:?}");
            let op = op.lock().unwrap();
            assert_eq!(op.total_files, op.processed_files);
            assert_eq!(op.total_bytes, op.processed_bytes);
            assert_eq!(fs::read(&source).unwrap(), before);
        }
    });
}

#[test]
fn truncated_archives_publish_nothing() {
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        for (index, (archive, _, _)) in fixtures(temp.path()).into_iter().enumerate() {
            let bytes = fs::read(&archive).unwrap();
            fs::write(&archive, &bytes[..32.min(bytes.len() / 2)]).unwrap();
            let target = temp.path().join(format!("output-{index}"));
            assert!(
                FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![archive.clone()],
                    Some(target.clone())
                )
                .is_err(),
                "{archive:?}"
            );
            assert!(!target.exists(), "{archive:?}");
        }
    });
}

#[test]
fn a_rejected_entry_and_a_cancellation_remove_only_the_owned_root() {
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("bad.zip");
        zip(&source, "safe.txt", b"safe", true);
        let target = temp.path().join("output");
        assert!(FileOperationManager::perform_extract(
            &operation(FileOpType::Extract),
            vec![source.clone()],
            Some(target.clone())
        )
        .is_err());
        assert!(!target.exists());
        assert!(!temp.path().join("outside").exists());
        zip(&source, "safe.txt", b"safe", false);
        let op = operation(FileOpType::Extract);
        op.lock()
            .unwrap()
            .cancel_flag
            .store(true, Ordering::Relaxed);
        assert!(
            FileOperationManager::perform_extract(&op, vec![source], Some(target.clone())).is_err()
        );
        assert!(!target.exists());
    });
}

/// Several threads decode inside the confined worker, under its filter and its limits.
#[test]
fn turbo_decodes_zip_members_side_by_side_in_the_confined_worker() {
    const MEMBERS: usize = 40;
    let content = |index: usize| -> Vec<u8> {
        (0..4_000_000 + index)
            .map(|i| ((i * (index + 3)) ^ (i / 251)) as u8)
            .collect()
    };
    let _slot = slot();
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("large.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for index in 0..MEMBERS {
            zip.start_file(index.to_string(), zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&content(index)).unwrap();
        }
        zip.finish().unwrap();
        let target = temp.path().join("target");
        let extract = || {
            let op = operation(FileOpType::Extract);
            op.lock().unwrap().turbo_flag.store(true, Ordering::Relaxed);
            FileOperationManager::perform_extract(&op, vec![archive.clone()], Some(target.clone()))
        };
        extract().unwrap();
        for index in 0..MEMBERS {
            let extracted = fs::read(target.join(index.to_string())).unwrap();
            assert!(extracted == content(index), "{index}");
        }
        fs::remove_dir_all(&target).unwrap();
        let mut damaged = fs::read(&archive).unwrap();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0x55;
        fs::write(&archive, damaged).unwrap();
        extract().unwrap_err();
        assert!(!target.exists());
    });
}

#[test]
fn a_selected_file_opens_and_exports_from_every_family() {
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
            for (index, (source, name, expected)) in fixtures(temp.path()).into_iter().enumerate() {
                let virtual_file = source.join(name);
                let cached =
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(&virtual_file)
                        .unwrap();
                assert_eq!(fs::read(&cached).unwrap(), expected, "{source:?}");
                let folder = temp.path().join(format!("export-{index}"));
                fs::create_dir(&folder).unwrap();
                let first = oxyde_archive::commands::archive::extract_archive_file_to(
                    &virtual_file,
                    &folder,
                )
                .unwrap()
                .path;
                let second = oxyde_archive::commands::archive::extract_archive_file_to(
                    &virtual_file,
                    &folder,
                )
                .unwrap()
                .path;
                assert_ne!(first, second);
                assert_eq!(fs::read(&first).unwrap(), expected);
                assert_eq!(
                    fs::read_dir(&folder).unwrap().count(),
                    2,
                    "staging left behind"
                );
                assert!(
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(
                        &source.join("absent.txt")
                    )
                    .is_err()
                );
            }
        });
    });
}

#[test]
fn every_writable_format_is_built_copied_into_and_read_back() {
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("école");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("note.txt"), b"original").unwrap();
        fs::create_dir(source.join("vide")).unwrap();
        let added = temp.path().join("added.txt");
        fs::write(&added, b"copied").unwrap();
        for extension in [
            "zip", "7z", "tar", "tar.zst", "tar.gz", "tar.xz", "tar.bz2", "tar.lz4",
        ] {
            let archive = temp.path().join(format!("mutate.{extension}"));
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            FileOperationManager::perform_copy(
                &operation(FileOpType::Copy),
                vec![added.clone()],
                Some(archive.clone()),
                false,
                None,
            )
            .unwrap();
            let target = temp
                .path()
                .join(format!("back-{}", extension.replace('.', "-")));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(target.clone()),
            )
            .unwrap();
            assert_eq!(
                fs::read(target.join("école/note.txt")).unwrap(),
                b"original",
                "{extension}"
            );
            assert_eq!(
                fs::read(target.join("added.txt")).unwrap(),
                b"copied",
                "{extension}"
            );
            assert!(target.join("école/vide").is_dir(), "{extension}");
        }
    });
}

#[test]
fn a_single_compressed_file_extracts_beside_its_archive_and_opens() {
    confined(|| {
        let content: Vec<u8> = (0..1_500_000u32).map(|value| (value % 251) as u8).collect();
        for (extension, data) in streams(&content) {
            let temp = tempfile::tempdir().unwrap();
            let source = temp.path().join(format!("notes.txt.{extension}"));
            fs::write(&source, &data).unwrap();
            for expected in ["notes.txt", "notes (1).txt"] {
                let op = operation(FileOpType::Extract);
                FileOperationManager::perform_extract(
                    &op,
                    vec![source.clone()],
                    Some(temp.path().join("notes.txt")),
                )
                .unwrap();
                assert_eq!(
                    fs::read(temp.path().join(expected)).unwrap(),
                    content,
                    "{extension}"
                );
                let op = op.lock().unwrap();
                assert_eq!(
                    op.destination.as_deref(),
                    Some(temp.path().join(expected).as_path()),
                    "{extension}"
                );
                assert_eq!(op.total_bytes, content.len() as u64);
                assert_eq!(op.processed_bytes, content.len() as u64);
            }
            assert_eq!(
                fs::read_dir(temp.path()).unwrap().count(),
                3,
                "{extension}: private folder left behind"
            );
            assert_eq!(fs::read(&source).unwrap(), data);
            let base = temp.path().join("cache");
            fs::create_dir(&base).unwrap();
            oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
                let opened = oxyde_archive::commands::archive::prepare_archive_file_for_open(
                    &source.join("notes.txt"),
                )
                .unwrap();
                assert_eq!(fs::read(opened).unwrap(), content, "{extension}");
                assert!(
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(
                        &source.join("other.txt")
                    )
                    .is_err()
                );
            });
        }
    });
}

#[test]
fn a_foreign_or_truncated_compressed_file_publishes_nothing() {
    confined(|| {
        let content = vec![7u8; 200_000];
        for (extension, data) in streams(&content) {
            for bytes in [
                b"plain text, not compressed".to_vec(),
                data[..data.len() / 2].to_vec(),
                Vec::new(),
            ] {
                let temp = tempfile::tempdir().unwrap();
                let source = temp.path().join(format!("notes.txt.{extension}"));
                fs::write(&source, &bytes).unwrap();
                let result = FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![source.clone()],
                    Some(temp.path().join("notes.txt")),
                );
                assert!(
                    result.is_err(),
                    "{extension} accepted {} bytes",
                    bytes.len()
                );
                assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1, "{extension}");
            }
        }
    });
}

/// `OXYDE_ARCHIVE_BENCH_DIR=<folder> python3 scripts/test_workers.py --offline -- cargo test --offline -p oxyde-integration-tests --test linux_archive_workers -- --ignored --nocapture`
#[test]
#[ignore = "measures throughput on a chosen filesystem"]
fn throughput() {
    let Some(root) = std::env::var_os("OXYDE_ARCHIVE_BENCH_DIR") else {
        return;
    };
    confined(|| {
        let temp = tempfile::tempdir_in(root).unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        let mut block = vec![0u8; 1024 * 1024];
        let mut value = 1u64;
        for (index, chunk) in block.chunks_mut(8).enumerate() {
            value = value
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(index as u64);
            chunk.copy_from_slice(&(value >> (index % 32)).to_le_bytes()[..chunk.len()]);
        }
        let mut large = fs::File::create(source.join("large.bin")).unwrap();
        for _ in 0..1024 {
            large.write_all(&block).unwrap();
        }
        for index in 0..2000 {
            fs::write(source.join(format!("small-{index}.txt")), &block[..4096]).unwrap();
        }
        for extension in ["tar", "zip", "tar.zst"] {
            let archive = temp.path().join(format!("bench.{extension}"));
            let started = std::time::Instant::now();
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let encoded = started.elapsed();
            let target = temp
                .path()
                .join(format!("out-{}", extension.replace('.', "-")));
            let started = std::time::Instant::now();
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(target.clone()),
            )
            .unwrap();
            println!(
                "{extension}: {} MiB, encode {encoded:.2?}, decode {:.2?}",
                fs::metadata(&archive).unwrap().len() >> 20,
                started.elapsed()
            );
            fs::remove_dir_all(&target).unwrap();
        }
    });
}

/// Executables grow by 5 % under Deflate: a fixed margin refused 1 GiB of them.
#[test]
#[ignore = "needs OXYDE_ARCHIVE_LARGE_FILE, about 1 GiB of data that Deflate expands"]
fn a_large_file_that_deflate_expands_joins_a_zip() {
    let Some(large) = std::env::var_os("OXYDE_ARCHIVE_LARGE_FILE") else {
        return;
    };
    confined(|| {
        let temp = tempfile::tempdir_in(Path::new(&large).parent().unwrap()).unwrap();
        let archive = temp.path().join("a.zip");
        match std::env::var_os("OXYDE_ARCHIVE_TARGET") {
            Some(target) => {
                fs::copy(target, &archive).unwrap();
            }
            None => zip(&archive, "petit.txt", b"safe", false),
        }
        let op = operation(FileOpType::Copy);
        op.lock().unwrap().compression_quality = "fast".into();
        FileOperationManager::perform_copy(
            &op,
            vec![large.into()],
            Some(archive.clone()),
            false,
            None,
        )
        .unwrap();
        println!("{} MiB", fs::metadata(&archive).unwrap().len() >> 20);
    });
}

#[path = "support/protected_archives.rs"]
mod protected_archives;

#[test]
fn encrypted_archives_extract_and_open_with_their_password() {
    protected_archives::encrypted_archives_extract_and_open_with_their_password();
}

#[test]
fn protected_archives_are_created_and_rebuilt_encrypted() {
    protected_archives::protected_archives_are_created_and_rebuilt_encrypted();
}

#[test]
fn rar_archives_extract_and_open_with_or_without_password() {
    protected_archives::rar_archives_extract_and_open_with_or_without_password();
}

#[test]
fn indexing_a_split_rar_refuses_its_password_as_its_check_does() {
    let _slot = slot();
    rar_sets::indexing_a_split_rar_refuses_its_password_as_its_check_does();
}

/// A split RAR is listed, extracted and opened from any of its volumes, through the broker.
#[test]
fn rar_volume_sets_list_extract_and_open() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    use oxyde_core::models::error::ArchivePasswordFailure;
    confined(|| {
        for (password, headers) in [
            (None, false),
            (Some("correct horse"), false),
            (Some("correct horse"), true),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let base = temp.path().join("cache");
            fs::create_dir(&base).unwrap();
            let volumes = rar_set(temp.path(), password, headers);
            let (first, second) = (&volumes[0], &volumes[1]);
            let list = |path: &Path| {
                oxyde_archive::commands::archive::list_archive_contents(
                    path.to_string_lossy().into_owned(),
                    String::new(),
                )
            };
            if headers {
                assert_eq!(
                    ArchivePasswordFailure::from_message(&list(first).unwrap_err().to_string()),
                    Some(ArchivePasswordFailure::Required)
                );
                remember(first, ArchiveSecret::new("wrong".into()).unwrap());
                let refused = oxyde_archive::commands::archive::verify_archive_password(first)
                    .unwrap_err()
                    .to_string();
                assert_eq!(
                    ArchivePasswordFailure::from_message(&refused),
                    Some(ArchivePasswordFailure::Wrong)
                );
            }
            if let Some(password) = password {
                remember(first, ArchiveSecret::new(password.into()).unwrap());
                oxyde_archive::commands::archive::verify_archive_password(first).unwrap();
            }
            let mut names: Vec<_> = list(first)
                .unwrap()
                .into_iter()
                .map(|entry| (entry.name, entry.size))
                .collect();
            names.sort();
            assert_eq!(
                names,
                [
                    ("docs".to_owned(), 0),
                    ("last.txt".to_owned(), 4),
                    ("noise.bin".to_owned(), 200_000)
                ]
            );
            if !headers {
                // Any volume opens the set.
                assert_eq!(list(second).unwrap().len(), 3);
            }
            let target = temp.path().join("out");
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![first.clone()],
                Some(target.clone()),
            )
            .unwrap();
            assert_eq!(
                fs::read(target.join("docs/note.txt")).unwrap(),
                b"secret payload"
            );
            assert_eq!(fs::read(target.join("noise.bin")).unwrap().len(), 200_000);
            assert_eq!(fs::read(target.join("last.txt")).unwrap(), b"tail");
            oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
                for (member, expected) in [
                    ("docs/note.txt", &b"secret payload"[..]),
                    ("last.txt", &b"tail"[..]),
                ] {
                    let cached = oxyde_archive::commands::archive::prepare_archive_file_for_open(
                        &first.join(member),
                    )
                    .unwrap();
                    assert_eq!(fs::read(cached).unwrap(), expected, "{member}");
                }
            });
            // A missing volume ends the set: nothing is published.
            fs::remove_file(volumes.last().unwrap()).unwrap();
            let cut = temp.path().join("cut");
            assert!(FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![first.clone()],
                Some(cut.clone())
            )
            .is_err());
            assert!(!cut.join("last.txt").exists());
            forget(first);
        }
    });
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    oxyde_platform_linux::platform::install();
    oxyde_archive::systems::archive_operations::install();
}

#[test]
fn files_of_a_tar_damaged_at_its_end_come_out_and_are_told_unverified() {
    let _slot = slot();
    damaged_end::files_come_out_and_are_told_unverified();
}

#[test]
fn a_tar_damaged_at_its_end_is_never_written_again() {
    let _slot = slot();
    damaged_end::the_archive_is_never_written_again();
}

#[test]
fn a_rebuilt_tar_damaged_at_its_end_replaces_no_other() {
    let _slot = slot();
    damaged_end::a_rebuilt_archive_that_proves_nothing_replaces_no_other();
}

#[test]
fn a_tar_damaged_at_its_end_replaces_no_file() {
    let _slot = slot();
    damaged_end::no_file_is_replaced();
}

#[test]
fn a_member_of_a_tar_damaged_at_its_end_opens_without_proving_it() {
    let _slot = slot();
    damaged_end::a_member_opens_without_proving_the_archive();
}

#[test]
fn a_link_never_leads_out_of_the_extracted_folder() {
    let _slot = slot();
    archive_links::a_link_never_leads_out_of_the_extracted_folder();
}

#[test]
fn an_archive_is_extracted_as_administrator() {
    let _slot = slot();
    archive_links::administered::an_archive_is_extracted_as_administrator();
}

#[test]
fn extracted_items_get_the_permissions_of_the_archive_as_administrator() {
    let _slot = slot();
    archive_links::administered::extracted_items_get_the_permissions_of_the_archive_as_administrator();
}

#[test]
fn a_compressed_file_is_extracted_as_administrator() {
    let _slot = slot();
    archive_links::administered::a_compressed_file_is_extracted_as_administrator();
}

#[test]
fn items_of_an_archive_are_copied_as_administrator() {
    let _slot = slot();
    archive_links::administered::items_of_an_archive_are_copied_as_administrator();
}

#[test]
fn nothing_is_written_through_a_link_nor_over_another_item() {
    let _slot = slot();
    archive_links::nothing_is_written_through_a_link_nor_over_another_item();
}

#[test]
fn links_that_stay_inside_are_created_as_the_archive_gives_them() {
    let _slot = slot();
    archive_links::links_that_stay_inside_are_created_as_the_archive_gives_them();
}

#[test]
fn hard_links_share_their_file_and_never_reach_outside() {
    let _slot = slot();
    archive_links::hard_links_share_their_file_and_never_reach_outside();
}

#[test]
fn a_pipe_is_never_created() {
    let _slot = slot();
    archive_links::a_pipe_is_never_created();
}

#[test]
fn an_extraction_stopped_between_two_links_leaves_nothing() {
    let _slot = slot();
    archive_links::an_extraction_stopped_between_two_links_leaves_nothing();
}

#[test]
fn an_archive_that_would_lose_an_item_is_never_changed() {
    let _slot = slot();
    archive_links::an_archive_that_would_lose_an_item_is_never_changed();
}

#[test]
fn links_copied_out_of_an_archive_stay_links() {
    let _slot = slot();
    archive_links::links_copied_out_of_an_archive_stay_links();
}

#[test]
fn one_file_decoded_alone_is_the_one_of_the_whole_archive() {
    let _slot = slot();
    archive_links::one_file::one_file_decoded_alone_is_the_one_of_the_whole_archive();
}

#[test]
fn one_file_whose_name_is_repeated_is_the_last_member() {
    let _slot = slot();
    archive_links::one_file::one_file_whose_name_is_repeated_is_the_last_member();
}

#[test]
fn one_file_that_fails_alone_is_told_as_ever() {
    let _slot = slot();
    archive_links::one_file::one_file_that_fails_alone_is_told_as_ever();
}

#[test]
fn one_file_of_an_archive_damaged_at_its_end_is_told_unverified() {
    let _slot = slot();
    archive_links::one_file::one_file_of_an_archive_damaged_at_its_end_is_told_unverified();
}

#[test]
fn one_file_decoded_alone_leaves_others_to_open() {
    let _slot = slot();
    archive_links::one_file::one_file_decoded_alone_leaves_others_to_open();
}

#[test]
fn one_file_decoded_alone_is_cancelled_at_once() {
    let _slot = slot();
    archive_links::one_file::one_file_decoded_alone_is_cancelled_at_once();
}

#[test]
fn the_conflict_of_one_file_is_the_one_of_the_whole_archive() {
    let _slot = slot();
    archive_links::one_file::the_conflict_of_one_file_is_the_one_of_the_whole_archive();
}

#[test]
fn links_are_browsed_and_opened_inside_their_archive() {
    let _slot = slot();
    archive_links::links_are_browsed_and_opened_inside_their_archive();
}

#[test]
fn a_split_rar_gives_its_links() {
    let _slot = slot();
    archive_links::a_split_rar_gives_its_links();
}

#[test]
fn a_file_opens_under_the_name_of_its_link() {
    let _slot = slot();
    archive_links::awkward::a_file_opens_under_the_name_of_its_link();
}

#[test]
fn a_folder_that_only_holds_links_is_copied() {
    let _slot = slot();
    archive_links::awkward::a_folder_that_only_holds_links_is_copied();
}

#[test]
fn a_linked_folder_of_windows_is_told_and_never_lost() {
    let _slot = slot();
    archive_links::awkward::a_linked_folder_of_windows_is_told_and_never_lost();
}

#[test]
fn a_small_file_served_by_a_driver_is_no_link() {
    let _slot = slot();
    archive_links::awkward::a_small_file_served_by_a_driver_is_no_link();
}

#[test]
fn a_small_file_kept_until_its_end_is_written_again() {
    let _slot = slot();
    archive_links::awkward::a_small_file_kept_until_its_end_is_written_again();
}

#[test]
fn a_target_too_long_for_the_disk_stops_nothing() {
    let _slot = slot();
    archive_links::awkward::a_target_too_long_for_the_disk_stops_nothing();
}

#[test]
fn following_links_can_be_stopped() {
    let _slot = slot();
    archive_links::awkward::following_links_can_be_stopped();
}

#[test]
fn a_selection_of_links_counts_them_alone() {
    let _slot = slot();
    archive_links::awkward::a_selection_of_links_counts_them_alone();
}

#[test]
fn a_name_too_long_for_the_disk_costs_no_other() {
    let _slot = slot();
    archive_questions::a_name_too_long_for_the_disk_costs_no_other();
}

#[test]
fn a_change_keeps_what_the_archive_says_of_the_others() {
    let _slot = slot();
    archive_links::extras::a_change_keeps_what_the_archive_says_of_the_others();
}

#[test]
fn a_change_keeps_every_other_member_as_it_was() {
    let _slot = slot();
    archive_links::changes::a_change_keeps_every_other_member_as_it_was();
}

#[test]
fn members_go_from_an_archive_to_another_as_they_are() {
    let _slot = slot();
    archive_links::changes::members_go_from_an_archive_to_another_as_they_are();
}

#[test]
fn links_moved_out_of_an_archive_leave_it_once_created() {
    let _slot = slot();
    archive_links::changes::links_moved_out_of_an_archive_leave_it_once_created();
}

#[test]
fn links_are_compressed_as_links() {
    let _slot = slot();
    archive_links::changes::links_are_compressed_as_links();
}

#[test]
fn links_go_into_an_archive_and_leave_their_folder_once_there() {
    let _slot = slot();
    archive_links::changes::links_go_into_an_archive_and_leave_their_folder_once_there();
}

#[test]
fn a_change_stopped_at_any_step_leaves_the_archive_as_it_was() {
    let _slot = slot();
    archive_links::changes::a_change_stopped_at_any_step_leaves_the_archive_as_it_was();
}

#[test]
fn a_link_replaces_and_is_replaced_in_an_archive() {
    let _slot = slot();
    archive_links::changes::a_link_replaces_and_is_replaced_in_an_archive();
}

#[test]
fn a_link_no_archive_can_store_is_named_before_anything() {
    let _slot = slot();
    archive_links::changes::a_link_no_archive_can_store_is_named_before_anything();
}

#[test]
fn a_link_that_could_not_come_back_is_not_moved_into_an_archive() {
    let _slot = slot();
    archive_links::changes::a_link_that_could_not_come_back_is_not_moved_into_an_archive();
}

#[test]
fn too_many_targets_are_refused_by_their_limit() {
    let _slot = slot();
    archive_links::changes::too_many_targets_are_refused_by_their_limit();
}

#[test]
fn an_archive_emptied_by_a_move_is_written_again() {
    let _slot = slot();
    archive_links::changes::an_archive_emptied_by_a_move_is_written_again();
}

#[test]
fn a_skipped_link_is_not_told_as_left() {
    let _slot = slot();
    archive_links::changes::a_skipped_link_is_not_told_as_left();
}

#[test]
fn a_repeated_name_is_listed_as_its_last_member() {
    let _slot = slot();
    archive_links::a_repeated_name_is_listed_as_its_last_member();
}

#[test]
fn a_late_agreement_does_not_shorten_the_extraction() {
    let _slot = slot();
    archive_links::administered::a_late_agreement_does_not_shorten_the_extraction();
}

#[test]
fn a_move_out_counts_what_it_moved() {
    let _slot = slot();
    archive_questions::a_move_out_counts_what_it_moved();
}

#[test]
fn an_archive_that_repeats_a_name_is_never_changed() {
    let _slot = slot();
    archive_links::an_archive_that_repeats_a_name_is_never_changed();
}

#[test]
fn a_backslash_in_a_target_is_a_character_outside_windows() {
    let _slot = slot();
    archive_links::a_backslash_in_a_target_is_a_character_outside_windows();
}

#[test]
fn extracted_items_keep_the_permissions_of_the_archive() {
    let _slot = slot();
    archive_links::extracted_items_keep_the_permissions_of_the_archive();
}

#[test]
fn a_new_archive_goes_without_what_the_user_skips() {
    let _slot = slot();
    archive_questions::a_new_archive_goes_without_what_the_user_skips();
}

#[test]
fn a_source_changed_before_its_turn_is_read_as_it_is_then() {
    let _slot = slot();
    archive_questions::a_source_changed_before_its_turn_is_read_as_it_is_then();
}

#[test]
fn a_name_that_no_archive_holds_is_left_with_its_source() {
    let _slot = slot();
    archive_questions::a_name_that_no_archive_holds_is_left_with_its_source();
}

#[test]
fn no_archive_is_made_of_nothing_nor_without_a_word() {
    let _slot = slot();
    archive_questions::no_archive_is_made_of_nothing_nor_without_a_word();
}

#[test]
fn no_new_archive_holds_a_part_of_a_file() {
    let _slot = slot();
    archive_questions::no_new_archive_holds_a_part_of_a_file();
}

#[test]
fn an_extraction_goes_on_without_what_the_user_skips() {
    let _slot = slot();
    archive_questions::an_extraction_goes_on_without_what_the_user_skips();
}

#[test]
fn a_full_disk_waits_and_nothing_is_extracted_twice() {
    let _slot = slot();
    archive_questions::a_full_disk_waits_and_nothing_is_extracted_twice();
}

#[test]
fn a_file_refused_at_its_end_leaves_nothing_behind() {
    let _slot = slot();
    archive_questions::a_file_refused_at_its_end_leaves_nothing_behind();
}

#[test]
fn a_damaged_member_costs_no_other() {
    let _slot = slot();
    archive_questions::a_damaged_member_costs_no_other();
}

#[test]
fn files_enter_an_archive_without_those_that_cannot_be_read() {
    let _slot = slot();
    archive_questions::files_enter_an_archive_without_those_that_cannot_be_read();
}

#[test]
fn a_source_stays_when_its_archive_left_during_the_question() {
    let _slot = slot();
    archive_questions::a_source_stays_when_its_archive_left_during_the_question();
}

#[test]
fn a_source_written_during_the_question_stays() {
    let _slot = slot();
    archive_questions::a_source_written_during_the_question_stays();
}

#[test]
fn a_file_that_fails_late_is_not_told_as_damaged() {
    let _slot = slot();
    archive_questions::a_file_that_fails_late_is_not_told_as_damaged();
}

#[test]
fn what_a_move_copied_is_checked_again_once_the_archive_is_written() {
    let _slot = slot();
    archive_questions::what_a_move_copied_is_checked_again_once_the_archive_is_written();
}

#[test]
fn an_archive_written_during_the_question_is_not_read_any_further() {
    let _slot = slot();
    archive_questions::an_archive_written_during_the_question_is_not_read_any_further();
}

#[test]
fn an_archive_dated_during_the_question_is_refused_outside_windows() {
    let _slot = slot();
    archive_questions::an_archive_dated_during_the_question_is_refused_outside_windows();
}

#[test]
fn a_member_moved_between_archives_replaces_the_one_there() {
    let _slot = slot();
    archive_questions::a_member_moved_between_archives_replaces_the_one_there();
}

#[test]
fn a_source_stays_when_its_archive_was_written_as_it_was_published() {
    let _slot = slot();
    archive_questions::a_source_stays_when_its_archive_was_written_as_it_was_published();
}
