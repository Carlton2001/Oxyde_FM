#![cfg(target_os = "windows")]
#[path = "../../platform-native/built_binary.rs"]
mod built_binary;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use oxyde_platform_api::utils::archive_io_protocol::with_worker_executable_for_tests;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
    time::{Duration, Instant},
};
#[path = "support/test_slots.rs"]
mod test_slots;
use test_slots::slot;
#[path = "support/archive_conflicts.rs"]
mod archive_conflicts;
#[path = "support/archive_index.rs"]
mod archive_index;
#[path = "support/archive_links.rs"]
mod archive_links;
#[path = "support/archive_questions.rs"]
mod archive_questions;
#[path = "support/archive_turbo.rs"]
mod archive_turbo;
#[path = "support/broker_cancellation.rs"]
mod broker_cancellation;
#[path = "support/cache_crash_recovery.rs"]
mod cache_crash_recovery;
#[path = "support/damaged_end.rs"]
mod damaged_end;
#[path = "support/grouped_publication.rs"]
mod grouped_publication;
#[path = "support/iso.rs"]
mod iso;
#[path = "support/member_dates.rs"]
mod member_dates;
#[path = "support/output_durability.rs"]
mod output_durability;
#[path = "support/provenance_mutation.rs"]
mod provenance_mutation;
#[path = "support/rar_sets.rs"]
mod rar_sets;
#[path = "support/seven_crc.rs"]
mod seven_crc;
#[path = "support/tar_fidelity.rs"]
mod tar_fidelity;
#[path = "support/tree_handles.rs"]
mod tree_handles;
#[path = "support/turbo_extraction.rs"]
mod turbo_extraction;

fn native<T>(run: impl FnOnce() -> T) -> T {
    oxyde_platform_windows::platform::fixtures::ArchiveWorkers::from_env().run(run)
}
fn operation(kind: FileOpType) -> Arc<Mutex<FileOperation>> {
    Arc::new(Mutex::new(FileOperation::new(kind, vec![], None, None)))
}
#[path = "support/protected_archives.rs"]
mod protected_archives;

#[test]
fn encrypted_archives_extract_and_open_with_their_password() {
    let _slot = slot();
    protected_archives::encrypted_archives_extract_and_open_with_their_password();
}

#[test]
fn protected_archives_are_created_and_rebuilt_encrypted() {
    let _slot = slot();
    protected_archives::protected_archives_are_created_and_rebuilt_encrypted();
}

#[test]
fn rar_archives_extract_and_open_with_or_without_password() {
    let _slot = slot();
    protected_archives::rar_archives_extract_and_open_with_or_without_password();
}

#[test]
fn only_files_the_user_keeps_wait_for_their_device() {
    let _slot = slot();
    output_durability::only_files_the_user_keeps_wait_for_their_device();
}

#[test]
fn indexing_a_split_rar_refuses_its_password_as_its_check_does() {
    let _slot = slot();
    rar_sets::indexing_a_split_rar_refuses_its_password_as_its_check_does();
}

fn assert_no_cache_entries(base: &Path) {
    let mut names: Vec<_> = fs::read_dir(base.join("oxyde-archive-open/v2"))
        .unwrap()
        .map(|item| item.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, [".cache-lock", ".cache-proof-key"]);
}
fn zip(path: &Path, name: &str, bytes: &[u8], unsafe_tail: bool) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let date = zip::DateTime::from_date_and_time(2009, 2, 13, 23, 31, 30).unwrap();
    let options = zip::write::SimpleFileOptions::default().last_modified_time(date);
    zip.start_file(name, options).unwrap();
    zip.write_all(bytes).unwrap();
    if unsafe_tail {
        zip.start_file("../outside", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"evil").unwrap();
    }
    zip.finish().unwrap();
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
    for (extension, data) in [
        ("tar", tar),
        ("tar.gz", gz.finish().unwrap()),
        ("tar.xz", xz.finish().unwrap()),
        ("tar.bz2", bz.finish().unwrap()),
        ("tar.zst", zst),
    ] {
        let path = root.join(format!("source.{extension}"));
        fs::write(&path, data).unwrap();
        fixtures.push((path, "docs/école.txt", b"safe"));
    }
    let path = root.join("source.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
    let mut entry = sevenz_rust2::ArchiveEntry::new_file("docs/école.txt");
    entry.has_last_modified_date = true;
    entry.last_modified_date = member_dates::of_seven_zip().try_into().unwrap();
    writer
        .push_archive_entry(entry, Some(std::io::Cursor::new(b"safe")))
        .unwrap();
    writer.finish().unwrap();
    fixtures.push((path, "docs/école.txt", b"safe"));
    let path = root.join("source.iso");
    iso::iso_fixture(&path);
    fixtures.push((path, "DOCS/README.TXT", b"ISO content"));
    fixtures
}

#[test]
fn production_truncated_archives_fail_without_publishing_in_all_eight_families() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for (index, (archive, _, _)) in fixtures(temp.path()).into_iter().enumerate() {
            let bytes = fs::read(&archive).unwrap();
            let truncated = &bytes[..32.min(bytes.len() / 2)];
            fs::write(&archive, truncated).unwrap();
            let output = temp.path().join(format!("output-{index}"));
            let error = FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(output.clone()),
            )
            .unwrap_err();
            assert!(
                oxyde_core::models::error::ArchiveProcessingFailure::from_message(&error),
                "{}: {error}",
                archive.display()
            );
            assert!(!output.exists());
            assert_eq!(fs::read(&archive).unwrap(), truncated);
            fs::OpenOptions::new().write(true).open(&archive).unwrap();
        }
    });
}

#[test]
fn native_rebuild_rejects_an_original_replaced_with_identical_content_and_date() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("identity.zip");
        let saved = temp.path().join("original-saved.zip");
        zip(&archive, "original", b"safe", false);
        let before = fs::read(&archive).unwrap();
        let modified = fs::metadata(&archive).unwrap().modified().unwrap();
        let bytes = before.clone();
        let moved = saved.clone();
        let error = with_hook_for_tests(
            move |stage, _, original| {
                if stage == Stage::BeforeOriginalCheck {
                    fs::rename(original, &moved)?;
                    fs::write(original, &bytes)?;
                    fs::File::options()
                        .write(true)
                        .open(original)?
                        .set_times(fs::FileTimes::new().set_modified(modified))?;
                }
                Ok(())
            },
            || {
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("new"),
                    "fast",
                )
            },
        )
        .unwrap_err();
        assert!(
            oxyde_core::models::error::ArchiveSourceConflict::from_message(&error.to_string()),
            "{error}"
        );
        assert_eq!(fs::read(&archive).unwrap(), before);
        assert_eq!(fs::read(&saved).unwrap(), before);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
    });
}

#[test]
fn production_full_extraction_uses_the_worker_for_all_eight_families() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for (index, (source, name, expected)) in fixtures(temp.path()).into_iter().enumerate() {
            let before = fs::read(&source).unwrap();
            let provenance = b"[ZoneTransfer]\r\nZoneId=3\r\n";
            oxyde_platform_windows::platform::platform()
                .write_file_provenance(&source, provenance)
                .unwrap();
            let target = temp.path().join(format!("output-{index}"));
            let op = operation(FileOpType::Extract);
            FileOperationManager::perform_extract(&op, vec![source.clone()], Some(target.clone()))
                .unwrap();
            assert_eq!(fs::read(target.join(name)).unwrap(), expected);
            assert_eq!(
                oxyde_platform_windows::platform::platform()
                    .read_file_provenance(&target.join(name))
                    .unwrap()
                    .as_deref(),
                Some(&provenance[..])
            );
            let op = op.lock().unwrap();
            assert_eq!(op.total_files, op.processed_files);
            assert_eq!(op.total_bytes, op.processed_bytes);
            assert!(op.processed_files > 0);
            assert_eq!(fs::read(&source).unwrap(), before);
            assert!(fs::File::options().write(true).open(&source).is_ok());
        }
    });
}

#[test]
fn rejected_index_and_cancelled_admission_remove_only_the_owned_empty_root() {
    let _slot = slot();
    native(|| {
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

#[test]
fn production_pause_cancel_preserves_foreign_children_and_source_snapshot() {
    let _slot = slot();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("large.zip");
    zip(&source, "docs/owned", &vec![42; 16 * 1024 * 1024], false);
    let before = fs::read(&source).unwrap();
    let target = temp.path().join("output");
    let op = operation(FileOpType::Extract);
    let (operation, archive, destination) = (op.clone(), source.clone(), target.clone());
    let worker = std::thread::spawn(move || {
        native(|| {
            FileOperationManager::perform_extract(&operation, vec![archive], Some(destination))
        })
    });
    let started = Instant::now();
    loop {
        if op.lock().unwrap().processed_bytes >= 65536 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(2));
    }
    op.lock().unwrap().pause_flag.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(200));
    let paused_bytes = op.lock().unwrap().processed_bytes;
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(op.lock().unwrap().processed_bytes, paused_bytes);
    assert!(fs::File::options().write(true).open(&source).is_err());
    assert!(fs::rename(&source, temp.path().join("renamed.zip")).is_err());
    fs::write(target.join("docs/foreign"), b"keep").unwrap();
    op.lock()
        .unwrap()
        .cancel_flag
        .store(true, Ordering::Relaxed);
    assert!(worker.join().unwrap().is_err());
    assert_eq!(fs::read(target.join("docs/foreign")).unwrap(), b"keep");
    assert!(!target.join("docs/owned").exists());
    assert_eq!(fs::read(source).unwrap(), before);
}

#[test]
fn workspace_decode_uses_native_worker_before_parent_owned_reconstruction() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.zip");
        zip(&path, "docs/original", b"safe", false);
        oxyde_archive::commands::archive::create_archive_directory_with_quality(
            &path.join("docs/new"),
            "fast",
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        assert_eq!(archive.by_name("docs/original").unwrap().size(), 4);
        assert!(archive.by_name("docs/new/").unwrap().is_dir());
    });
}

#[test]
fn native_mutations_and_transfers_preserve_all_four_reconstruction_formats() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("école");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("note.txt"), b"original").unwrap();
        let added = temp.path().join("added");
        fs::create_dir(&added).unwrap();
        fs::write(added.join("copy.txt"), b"copied").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for extension in ["zip", "7z", "tar", "tar.zst"] {
            let archive = temp.path().join(format!("mutate.{extension}"));
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let before = fs::read(&archive).unwrap();
            let provenance = b"[ZoneTransfer]\r\nZoneId=3\r\n";
            oxyde_platform_windows::platform::platform()
                .write_file_provenance(&archive, provenance)
                .unwrap();
            let roots = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
            let observed = roots.clone();
            oxyde_archive::utils::archive_mutation_test::with_hook_for_tests(
                move |stage, root, _| {
                    if stage == oxyde_archive::utils::archive_mutation_test::Stage::BeforeRebuild {
                        observed.lock().unwrap().push(root.into());
                    }
                    Ok(())
                },
                || {
                    FileOperationManager::perform_copy(
                        &operation(FileOpType::Copy),
                        vec![added.clone()],
                        Some(archive.clone()),
                        false,
                        None,
                    )
                    .unwrap();
                    runtime
                        .block_on(oxyde_archive::commands::io::rename_item_controlled(
                            archive.join("added").to_string_lossy().into_owned(),
                            archive.join("renamed").to_string_lossy().into_owned(),
                            "fast".into(),
                            Arc::new(std::sync::atomic::AtomicBool::new(false)),
                        ))
                        .unwrap();
                    // The volume of the view finds the item itself under its new spelling.
                    for (from, to) in [("renamed", "RENAMED"), ("RENAMED", "renamed")] {
                        runtime
                            .block_on(oxyde_archive::commands::io::rename_item_controlled(
                                archive.join(from).to_string_lossy().into_owned(),
                                archive.join(to).to_string_lossy().into_owned(),
                                "fast".into(),
                                Arc::new(std::sync::atomic::AtomicBool::new(false)),
                            ))
                            .unwrap();
                        let listed = oxyde_archive::commands::archive::list_archive_contents(
                            archive.to_string_lossy().into_owned(),
                            String::new(),
                        );
                        assert!(listed.unwrap().iter().any(|entry| entry.name == to));
                    }
                    FileOperationManager::perform_delete(
                        &operation(FileOpType::Delete),
                        vec![archive.join("école")],
                    )
                    .unwrap();
                },
            );
            for root in roots.lock().unwrap().iter() {
                assert!(!root.exists(), "workspace leaked: {}", root.display());
            }
            assert_ne!(fs::read(&archive).unwrap(), before);
            assert_eq!(
                oxyde_platform_windows::platform::platform()
                    .read_file_provenance(&archive)
                    .unwrap()
                    .as_deref(),
                Some(&provenance[..])
            );
            let destination = temp.path().join(format!("destination.{extension}"));
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![],
                Some(destination.clone()),
            )
            .unwrap();
            FileOperationManager::perform_copy(
                &operation(FileOpType::Move),
                vec![archive.join("renamed")],
                Some(destination.clone()),
                true,
                None,
            )
            .unwrap();
            let output = temp.path().join(format!("out-{extension}"));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![destination],
                Some(output.clone()),
            )
            .unwrap();
            assert_eq!(
                fs::read(output.join("renamed/copy.txt")).unwrap(),
                b"copied"
            );
            let output = temp.path().join(format!("empty-{extension}"));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive],
                Some(output.clone()),
            )
            .unwrap();
            assert_eq!(fs::read_dir(output).unwrap().count(), 0);
            assert!(fs::read_dir(temp.path()).unwrap().all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".oxyde-")));
        }
    });
}

#[test]
fn rebuild_refuses_foreign_workspace_objects_and_changed_original_bytes() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for replace in [false, true] {
            let archive = temp.path().join(format!("foreign-{replace}.zip"));
            zip(&archive, "docs/original", b"safe", false);
            let before = fs::read(&archive).unwrap();
            let roots = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
            let observed = roots.clone();
            let result = with_hook_for_tests(
                move |stage, root, _| {
                    if stage == Stage::BeforeRebuild {
                        observed.lock().unwrap().push(root.into());
                        let path = root.join(if replace { "docs/original" } else { "foreign" });
                        if replace {
                            fs::remove_file(&path)?;
                        }
                        fs::write(path, b"foreign")?;
                    }
                    Ok(())
                },
                || {
                    oxyde_archive::commands::archive::create_archive_directory_with_quality(
                        &archive.join("docs/new"),
                        "fast",
                    )
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read(&archive).unwrap(), before);
            let root = roots.lock().unwrap()[0].clone();
            let recovery = oxyde_core::models::error::ArchiveRecoveryFailure::from_message(
                &result.unwrap_err().to_string(),
            )
            .unwrap();
            assert!(!recovery.completed);
            assert!(recovery
                .locations
                .iter()
                .any(|path| Path::new(path) == root));
            assert_eq!(
                fs::read(root.join(if replace { "docs/original" } else { "foreign" })).unwrap(),
                b"foreign"
            );
            assert!(!root.join("docs/new").exists());
            fs::remove_dir_all(root).unwrap(); // This test owns its complete fixture, including the injected witness.
        }
        let archive = temp.path().join("changed.zip");
        zip(&archive, "original", b"safe", false);
        let before = fs::read(&archive).unwrap();
        let modified = fs::metadata(&archive).unwrap().modified().unwrap();
        let result = with_hook_for_tests(
            move |stage, _, archive| {
                if stage == Stage::BeforeOriginalCheck {
                    let mut bytes = fs::read(archive)?;
                    bytes[0] ^= 1;
                    fs::write(archive, bytes)?;
                    fs::File::options()
                        .write(true)
                        .open(archive)?
                        .set_modified(modified)?;
                }
                Ok(())
            },
            || {
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("new"),
                    "fast",
                )
            },
        );
        assert!(
            oxyde_core::models::error::ArchiveSourceConflict::from_message(
                &result.unwrap_err().to_string()
            )
        );
        let mut changed = before;
        changed[0] ^= 1;
        assert_eq!(fs::read(archive).unwrap(), changed);
    });
}

#[test]
fn native_rebuild_rolls_back_or_keeps_original_backup_on_publication_failure() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for collision in [false, true] {
            let archive = temp.path().join(format!("rollback-{collision}.zip"));
            zip(&archive, "original", b"safe", false);
            let before = fs::read(&archive).unwrap();
            let backup = Arc::new(Mutex::new(None::<PathBuf>));
            let observed = backup.clone();
            let result = with_hook_for_tests(
                move |stage, archive, saved| {
                    if stage == Stage::AfterBackup {
                        *observed.lock().unwrap() = Some(saved.into());
                        if collision {
                            fs::write(archive, b"foreign replacement")?;
                            return Ok(());
                        }
                        return Err(std::io::Error::other("injected publication failure"));
                    }
                    Ok(())
                },
                || {
                    oxyde_archive::commands::archive::create_archive_directory_with_quality(
                        &archive.join("new"),
                        "fast",
                    )
                },
            );
            assert!(result.is_err());
            let backup = backup.lock().unwrap().clone().unwrap();
            if collision {
                let recovery = oxyde_core::models::error::ArchiveRecoveryFailure::from_message(
                    &result.unwrap_err().to_string(),
                )
                .unwrap();
                assert!(!recovery.completed);
                assert!(recovery
                    .locations
                    .iter()
                    .any(|path| Path::new(path) == backup));
                assert_eq!(fs::read(&archive).unwrap(), b"foreign replacement");
                assert_eq!(fs::read(&backup).unwrap(), before);
            } else {
                assert_eq!(fs::read(&archive).unwrap(), before);
                assert!(!backup.exists());
            }
            assert!(fs::read_dir(temp.path()).unwrap().all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".oxyde-work-")));
        }
    });
}

#[test]
fn native_commit_finishes_publication_after_backup_even_if_cancel_arrives() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("cancel.zip");
        zip(&archive, "original", b"safe", false);
        let operation = operation(FileOpType::Copy);
        let cancel = operation.lock().unwrap().cancel_flag.clone();
        let source = temp.path().join("added");
        fs::write(&source, b"new").unwrap();
        with_hook_for_tests(
            move |stage, _, _| {
                if stage == Stage::AfterBackup {
                    cancel.store(true, Ordering::Relaxed);
                }
                Ok(())
            },
            || {
                FileOperationManager::perform_copy(
                    &operation,
                    vec![source],
                    Some(archive.clone()),
                    false,
                    None,
                )
            },
        )
        .unwrap();
        let mut result = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
        assert_eq!(result.by_name("added").unwrap().size(), 3);
        assert!(operation
            .lock()
            .unwrap()
            .cancel_flag
            .load(Ordering::Relaxed));
        assert!(fs::read_dir(temp.path()).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".oxyde-")));
    });
}

#[test]
fn replacing_a_workspace_file_uses_owned_deletion_and_exclusive_publication() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("replace.zip");
        zip(&archive, "file", b"old", false);
        let source = temp.path().join("file");
        fs::write(&source, b"replacement").unwrap();
        let resolutions = std::collections::HashMap::from([(
            source.to_string_lossy().into_owned(),
            oxyde_platform_api::models::ConflictAction::Replace,
        )]);
        FileOperationManager::perform_copy(
            &operation(FileOpType::Copy),
            vec![source],
            Some(archive.clone()),
            false,
            Some(resolutions),
        )
        .unwrap();
        let mut result = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
        assert_eq!(result.by_name("file").unwrap().size(), 11);
    });
}

#[test]
fn a_completed_update_reports_a_retained_backup_instead_of_silent_success() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("cleanup.zip");
        zip(&archive, "original", b"safe", false);
        let before = fs::read(&archive).unwrap();
        let backup = Arc::new(Mutex::new(None::<PathBuf>));
        let observed = backup.clone();
        let result = with_hook_for_tests(
            move |stage, _, path| {
                if stage == Stage::BeforeBackupRemoval {
                    *observed.lock().unwrap() = Some(path.into());
                    return Err(std::io::Error::other("injected cleanup failure"));
                }
                Ok(())
            },
            || {
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("new"),
                    "fast",
                )
            },
        );
        let report = oxyde_core::models::error::ArchiveRecoveryFailure::from_message(
            &result.unwrap_err().to_string(),
        )
        .unwrap();
        assert!(report.completed);
        let backup = backup.lock().unwrap().clone().unwrap();
        assert!(report
            .locations
            .iter()
            .any(|path| Path::new(path) == backup));
        assert_eq!(fs::read(backup).unwrap(), before);
        let mut result = zip::ZipArchive::new(fs::File::open(&archive).unwrap()).unwrap();
        assert!(result.by_name("new/").unwrap().is_dir());
    });
}

#[test]
#[allow(clippy::permissions_set_readonly_false)]
fn an_archive_marked_read_only_is_never_replaced() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        for marked_meanwhile in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let archive = temp.path().join("protected.zip");
            zip(&archive, "original", b"safe", false);
            let before = fs::read(&archive).unwrap();
            let mark = |archive: &Path, read_only| {
                let mut permissions = fs::metadata(archive)?.permissions();
                permissions.set_readonly(read_only);
                fs::set_permissions(archive, permissions)
            };
            if !marked_meanwhile {
                mark(&archive, true).unwrap();
            }
            let result = with_hook_for_tests(
                move |stage, _, archive| {
                    if marked_meanwhile && stage == Stage::BeforeOriginalCheck {
                        mark(archive, true)?;
                    }
                    Ok(())
                },
                || {
                    oxyde_archive::commands::archive::create_archive_directory_with_quality(
                        &archive.join("new"),
                        "fast",
                    )
                },
            );
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains(oxyde_core::models::error::ARCHIVE_READ_ONLY),
                "{error}"
            );
            assert_eq!(fs::read(&archive).unwrap(), before);
            assert!(fs::metadata(&archive).unwrap().permissions().readonly());
            // Neither a rebuild nor a backup is left beside it.
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
            mark(&archive, false).unwrap();
        }
    });
}

#[test]
fn interrupted_preparation_leaves_every_original_archive_unchanged() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.zip");
        let target = temp.path().join("target.zip");
        zip(&source, "chosen", b"safe", false);
        FileOperationManager::perform_compress(
            &operation(FileOpType::Compress),
            vec![],
            Some(target.clone()),
        )
        .unwrap();
        let before = fs::read(&source).unwrap();
        let target_before = fs::read(&target).unwrap();
        let op = operation(FileOpType::Move);
        let cancel = op.lock().unwrap().cancel_flag.clone();
        let result = with_hook_for_tests(
            move |stage, _, archive| {
                if stage == Stage::BeforeOriginalCheck
                    && archive.file_name().is_some_and(|name| name == "source.zip")
                {
                    cancel.store(true, Ordering::Relaxed);
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "Operation cancelled",
                    ));
                }
                Ok(())
            },
            || {
                FileOperationManager::perform_copy(
                    &op,
                    vec![source.join("chosen")],
                    Some(target.clone()),
                    true,
                    None,
                )
            },
        );
        let error = result.unwrap_err();
        assert!(error.contains("Operation cancelled"));
        assert!(
            oxyde_core::models::error::ArchiveRecoveryFailure::from_message(&error).is_none(),
            "{error}"
        );
        assert_eq!(fs::read(source).unwrap(), before);
        assert_eq!(fs::read(target).unwrap(), target_before);
    });
}

#[test]
fn production_selected_cache_and_permanent_export_cover_all_eight_families() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
            for (index, (source, name, expected)) in fixtures(temp.path()).into_iter().enumerate() {
                let provenance = b"[ZoneTransfer]\r\nZoneId=3\r\n";
                oxyde_platform_windows::platform::platform()
                    .write_file_provenance(&source, provenance)
                    .unwrap();
                let before = fs::read(&source).unwrap();
                let virtual_file = source.join(name);
                let cached =
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(&virtual_file)
                        .unwrap();
                assert_eq!(fs::read(&cached).unwrap(), expected);
                let payload = cached
                    .ancestors()
                    .find(|path| path.file_name().is_some_and(|name| name == "data"))
                    .unwrap();
                let files: Vec<_> = walkdir::WalkDir::new(payload)
                    .into_iter()
                    .map(Result::unwrap)
                    .filter(|entry| entry.file_type().is_file())
                    .collect();
                assert_eq!(files.len(), 1);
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
                assert_eq!(fs::read(&second).unwrap(), expected);
                assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
                for path in [&cached, &first, &second] {
                    assert_eq!(
                        oxyde_platform_windows::platform::platform()
                            .read_file_provenance(path)
                            .unwrap()
                            .as_deref(),
                        Some(&provenance[..])
                    );
                }
                assert_eq!(fs::read(source).unwrap(), before);
            }
        });
    });
}

#[test]
fn selected_failure_keeps_cache_and_export_clean_and_refuses_missing_or_directory_members() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
            let source = temp.path().join("bad.zip");
            zip(&source, "docs/safe", b"safe", true);
            let export = temp.path().join("export");
            fs::create_dir(&export).unwrap();
            for name in ["docs/safe", "missing", "docs"] {
                assert!(
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(
                        &source.join(name)
                    )
                    .is_err()
                );
                assert!(oxyde_archive::commands::archive::extract_archive_file_to(
                    &source.join(name),
                    &export
                )
                .is_err());
                assert_eq!(fs::read_dir(&export).unwrap().count(), 0);
                assert_no_cache_entries(&base);
            }
            assert!(!temp.path().join("outside").exists());
        });
    });
}

#[test]
fn selected_seven_wrapper_verifies_unselected_block_crc_tail_before_publication() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
            let source = temp.path().join("block.7z");
            let folder = temp.path().join("export");
            fs::create_dir(&folder).unwrap();
            for corrupt in [true, false] {
                seven_crc::block_crc_fixture_with_method(&source, corrupt, 0);
                let virtual_file = source.join("selected.txt");
                let cached =
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(&virtual_file);
                let exported = oxyde_archive::commands::archive::extract_archive_file_to(
                    &virtual_file,
                    &folder,
                );
                if corrupt {
                    assert!(cached.is_err());
                    assert!(exported.is_err());
                    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
                    assert_no_cache_entries(&base);
                } else {
                    assert_eq!(fs::read(cached.unwrap()).unwrap(), b"safe");
                    assert_eq!(fs::read(exported.unwrap().path).unwrap(), b"safe");
                }
            }
        });
    });
}

#[test]
fn production_encoder_roundtrips_all_formats_qualities_dates_and_incompressible_sources() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("école_日本語");
        fs::create_dir(&folder).unwrap();
        fs::create_dir(folder.join("empty-dir")).unwrap();
        fs::write(folder.join("empty.txt"), []).unwrap();
        let path = folder.join("data.bin");
        let mut random = 0xdeadbeefu32;
        let content: Vec<_> = (0..(1024 * 1024 + 13))
            .map(|_| {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                random as u8
            })
            .collect();
        fs::write(&path, &content).unwrap();
        let modified = std::time::UNIX_EPOCH + Duration::new(1234567890, 123456700);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let other = temp.path().join("other.txt");
        fs::write(&other, b"second selection").unwrap();
        for extension in ["zip", "7z", "tar", "tar.zst"] {
            for quality in ["fast", "normal", "best"] {
                let archive = temp.path().join(format!("roundtrip-{quality}.{extension}"));
                let op = operation(FileOpType::Compress);
                op.lock().unwrap().compression_quality = quality.into();
                FileOperationManager::perform_compress(
                    &op,
                    vec![folder.clone(), other.clone()],
                    Some(archive.clone()),
                )
                .unwrap();
                {
                    let op = op.lock().unwrap();
                    assert_eq!(op.total_bytes, op.processed_bytes);
                    assert_eq!(op.total_files, op.processed_files);
                }
                let target = temp.path().join(format!("decoded-{quality}-{extension}"));
                FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![archive],
                    Some(target.clone()),
                )
                .unwrap();
                let data = target.join("école_日本語/data.bin");
                assert_eq!(fs::read(&data).unwrap(), content);
                assert_eq!(
                    fs::read(target.join("other.txt")).unwrap(),
                    b"second selection"
                );
                assert!(target.join("école_日本語/empty-dir").is_dir());
                assert_eq!(
                    fs::metadata(target.join("école_日本語/empty.txt"))
                        .unwrap()
                        .len(),
                    0
                );
                if extension != "zip" {
                    let actual = fs::metadata(&data).unwrap().modified().unwrap();
                    if extension == "7z" {
                        assert_eq!(actual, modified);
                    } else {
                        assert_eq!(
                            actual
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_secs(),
                            1234567890
                        );
                    }
                }
            }
        }
        assert_eq!(fs::read(path).unwrap(), content);
    });
}

#[test]
fn production_compression_boundaries_fail_before_worker_or_staging_and_preserve_collision() {
    let _slot = slot();
    use oxyde_archive_protocol::utils::archive_limits::ArchiveLimits;
    use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        fs::write(&source, b"1234").unwrap();
        let target = temp.path().join("archive.zip");
        let limits = ArchiveLimits {
            max_entries: 1,
            max_bytes: 4,
            max_depth: 1,
            ..ArchiveLimits::EXTRACTION
        };
        let error =
            with_worker_executable_for_tests(&temp.path().join("missing-worker.exe"), || {
                oxyde_archive::systems::archive_operations::compress_with_limits_for_tests(
                    &operation(FileOpType::Compress),
                    vec![source.clone()],
                    Some(target.clone()),
                    ArchiveLimits {
                        max_bytes: 3,
                        ..limits
                    },
                )
            })
            .unwrap_err();
        assert_eq!(
            ArchiveLimitFailure::from_message(&error),
            Some(ArchiveLimitFailure {
                kind: ArchiveLimitKind::SourceBytes,
                limit: 3
            })
        );
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        fs::write(&target, b"existing").unwrap();
        let op = operation(FileOpType::Compress);
        oxyde_archive::systems::archive_operations::compress_with_limits_for_tests(
            &op,
            vec![source.clone()],
            Some(target.clone()),
            limits,
        )
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"existing");
        assert_ne!(op.lock().unwrap().destination.as_ref(), Some(&target));
        let folder = temp.path().join("tree");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("file"), b"x").unwrap();
        for (limits, expected) in [
            (
                ArchiveLimits {
                    max_entries: 1,
                    max_depth: 2,
                    ..limits
                },
                ArchiveLimitKind::Entries,
            ),
            (
                ArchiveLimits {
                    max_entries: 2,
                    ..limits
                },
                ArchiveLimitKind::Depth,
            ),
            (
                ArchiveLimits {
                    max_duration: Duration::ZERO,
                    ..limits
                },
                ArchiveLimitKind::Seconds,
            ),
        ] {
            let rejected = temp.path().join("rejected.zip");
            let error = oxyde_archive::systems::archive_operations::compress_with_limits_for_tests(
                &operation(FileOpType::Compress),
                vec![folder.clone()],
                Some(rejected.clone()),
                limits,
            )
            .unwrap_err();
            assert_eq!(
                ArchiveLimitFailure::from_message(&error).unwrap().kind,
                expected
            );
            assert!(!rejected.exists());
        }
        assert_eq!(fs::read(source).unwrap(), b"1234");
    });
}

#[test]
fn production_turbo_preserves_zip_quality_and_empty_encoders_finish() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        fs::write(&source, vec![b'x'; 1024 * 1024]).unwrap();
        let mut sizes = Vec::new();
        for turbo in [false, true] {
            let archive = temp.path().join(format!("turbo-{turbo}.zip"));
            let op = operation(FileOpType::Compress);
            {
                let op = op.lock().unwrap();
                op.turbo_flag.store(turbo, Ordering::Relaxed);
            }
            op.lock().unwrap().compression_quality = "best".into();
            FileOperationManager::perform_compress(
                &op,
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let mut zip = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
            sizes.push(zip.by_index(0).unwrap().compressed_size());
        }
        assert_eq!(sizes[0], sizes[1]);
        for extension in ["zip", "7z", "tar", "tar.zst"] {
            let archive = temp.path().join(format!("empty.{extension}"));
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![],
                Some(archive.clone()),
            )
            .unwrap();
            let target = temp.path().join(format!("empty-{extension}"));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive],
                Some(target.clone()),
            )
            .unwrap();
            assert_eq!(fs::read_dir(target).unwrap().count(), 0);
        }
    });
}

#[test]
fn production_encoding_pause_cancel_and_launch_failure_never_publish() {
    let _slot = slot();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    fs::write(&source, vec![42; 16 * 1024 * 1024]).unwrap();
    let archive = temp.path().join("result.zip");
    let op = operation(FileOpType::Compress);
    let (work, input, target) = (op.clone(), source.clone(), archive.clone());
    let child = std::thread::spawn(move || {
        native(|| FileOperationManager::perform_compress(&work, vec![input], Some(target)))
    });
    let started = Instant::now();
    loop {
        if op.lock().unwrap().processed_bytes >= 65536 {
            break;
        }
        // Other round-trip cases share the bulk admission. Its wait is separate
        // from the active worker deadline and can include several 7z qualities.
        if child.is_finished() || started.elapsed() >= Duration::from_secs(90) {
            op.lock()
                .unwrap()
                .cancel_flag
                .store(true, Ordering::Relaxed);
            let result = child.join().unwrap();
            panic!("Encoder did not reach its first bytes after admission: {result:?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    op.lock().unwrap().pause_flag.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(200));
    let bytes = op.lock().unwrap().processed_bytes;
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(op.lock().unwrap().processed_bytes, bytes);
    // Sources share writes, as copies do (an open workbook stays compressible),
    // but stay held against deletion and renaming.
    assert!(fs::rename(&source, temp.path().join("renamed")).is_err());
    op.lock()
        .unwrap()
        .cancel_flag
        .store(true, Ordering::Relaxed);
    assert!(child.join().unwrap().is_err());
    assert!(!archive.exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    let error = with_worker_executable_for_tests(&temp.path().join("absent.exe"), || {
        FileOperationManager::perform_compress(
            &operation(FileOpType::Compress),
            vec![source.clone()],
            Some(archive.clone()),
        )
    });
    assert!(error.is_err());
    assert!(!archive.exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    native(|| {
        FileOperationManager::perform_compress(
            &operation(FileOpType::Compress),
            vec![source],
            Some(archive),
        )
        .unwrap()
    });
}

#[test]
fn zip_members_keep_their_dates_through_compression_and_extraction() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("dated.txt");
        fs::write(&source, b"dated").unwrap();
        // 2021-06-15 10:20:30 UTC; DOS dates keep even seconds.
        let date = std::time::UNIX_EPOCH + Duration::from_secs(1_623_752_430);
        fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(date)
            .unwrap();
        let archive = temp.path().join("dated.zip");
        FileOperationManager::perform_compress(
            &operation(FileOpType::Compress),
            vec![source],
            Some(archive.clone()),
        )
        .unwrap();
        let output = temp.path().join("output");
        FileOperationManager::perform_extract(
            &operation(FileOpType::Extract),
            vec![archive],
            Some(output.clone()),
        )
        .unwrap();
        let extracted = fs::metadata(output.join("dated.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(extracted, date);
    });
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
fn a_junction_is_stored_with_the_folder_it_leads_to() {
    let _slot = slot();
    archive_links::changes::a_junction_is_stored_with_the_folder_it_leads_to();
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    oxyde_platform_windows::platform::install();
    oxyde_archive::systems::archive_operations::install();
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
#[ignore = "requires OXYDE_TEST_EXFAT, a folder on an exFAT volume"]
fn files_move_through_archives_on_exfat() {
    let _slot = slot();
    archive_questions::files_move_through_archives_on_exfat();
}
