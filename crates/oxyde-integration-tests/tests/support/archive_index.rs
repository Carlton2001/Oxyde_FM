//! Kept indexes in production: real workers, then none, to tell a reading from a reuse.
use super::{fixtures, native, operation, rar_sets, slot};
use oxyde_archive::commands::archive::{
    index_archive_for_preview, index_held_for_tests, list_archive_contents,
    list_archive_contents_checked, verify_archive_password,
};
use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
use oxyde_core::models::{error::ArchivePasswordFailure, file_entry::FileEntry, CommandError};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use oxyde_platform_api::platform::platform;
#[cfg(target_os = "linux")]
use oxyde_platform_linux::platform::fixtures::ArchiveWorkers;
#[cfg(target_os = "windows")]
use oxyde_platform_windows::platform::fixtures::ArchiveWorkers;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

/// Past the step of a file system's clock, before which nothing is kept.
fn settle() {
    std::thread::sleep(Duration::from_millis(2_100));
}

/// Runs `action` where every worker is missing: only a kept index can answer.
fn without_workers<T>(action: impl FnOnce() -> T) -> T {
    let missing = std::env::current_dir().unwrap().join("no-such-worker");
    ArchiveWorkers {
        list: missing.clone(),
        io: missing,
    }
    .run(action)
}

fn list(archive: &Path, internal: &str) -> Result<Vec<FileEntry>, CommandError> {
    list_archive_contents(archive.to_string_lossy().into_owned(), internal.into())
}

fn tree(archive: &Path) -> Result<Vec<FileEntry>, CommandError> {
    index_archive_for_preview(archive, &Default::default())
}

fn text(entries: Result<Vec<FileEntry>, CommandError>) -> String {
    format!("{:?}", entries.unwrap())
}

fn names(entries: &[FileEntry]) -> Vec<&str> {
    let mut names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// `internal` as the worker lists it alone, without index.
fn alone(archive: &Path, internal: &str) -> Vec<FileEntry> {
    let listed = platform().list_archive_directory(archive, None, internal, false, &|| Ok(()));
    listed.unwrap().entries
}

/// Archives of every format with their password, if any, and one of their folders.
fn every_format(root: &Path) -> Vec<(PathBuf, &'static str, Option<&'static str>)> {
    let mut archives: Vec<_> = fixtures(root)
        .into_iter()
        .map(|(archive, name, _)| (archive, name.split('/').next().unwrap(), None))
        .collect();
    let stream = root.join("notes.txt.gz");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    io::Write::write_all(&mut gz, b"content").unwrap();
    fs::write(&stream, gz.finish().unwrap()).unwrap();
    archives.push((stream, "", None));

    let mut writer = zip::ZipWriter::new(fs::File::create(root.join("locked.zip")).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "right");
    writer.start_file("docs/note.txt", options).unwrap();
    io::Write::write_all(&mut writer, b"secret").unwrap();
    writer.finish().unwrap();
    archives.push((root.join("locked.zip"), "docs", Some("right")));
    let source = root.join("to-lock");
    fs::create_dir_all(source.join("docs")).unwrap();
    fs::write(source.join("docs").join("note.txt"), b"secret").unwrap();
    let seven = root.join("locked.7z");
    sevenz_rust2::compress_to_path_encrypted(&source, &seven, "right".into()).unwrap();
    archives.push((seven, "docs", Some("right")));
    for (name, password) in [("plain.rar", None), ("locked.rar", Some("right"))] {
        let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50)
            .password(password.map(|text: &str| text.as_bytes().to_vec()))
            .header_encryption(password.is_some());
        for name in ["docs/note.txt", "last.txt"] {
            builder
                .add_bytes(name.into(), b"secret".to_vec(), None, None)
                .unwrap();
        }
        fs::write(root.join(name), builder.to_bytes().unwrap()).unwrap();
        archives.push((root.join(name), "docs", password));
    }
    archives
}

/// One reply for a folder and its index, against the two replies that give them apart.
#[test]
fn a_folder_and_its_index_read_at_once_equal_those_read_apart() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for (archive, folder, password) in every_format(temp.path()) {
            let secret = |text: &str| ArchiveSecret::new(text.into()).unwrap();
            let listed = |internal: &str, password: Option<&str>, with_index: bool| {
                platform().list_archive_directory(
                    &archive,
                    password.map(secret).as_ref(),
                    internal,
                    with_index,
                    &|| Ok(()),
                )
            };
            let whole = platform()
                .index_archive_contents(&archive, password.map(secret).as_ref(), None, &|| Ok(()))
                .unwrap();
            for internal in ["", folder] {
                let at_once = listed(internal, password, true).unwrap();
                let apart = listed(internal, password, false).unwrap();
                assert!(!apart.entries.is_empty() && apart.index.is_none());
                assert_eq!(
                    format!("{:?}", at_once.entries),
                    format!("{:?}", apart.entries),
                    "{archive:?} {internal}"
                );
                // The Linux sandbox names a compressed file otherwise: no index beside it.
                if cfg!(target_os = "linux") && archive.ends_with("notes.txt.gz") {
                    assert!(at_once.index.is_none());
                    continue;
                }
                let index = at_once.index.unwrap().validate(&archive).unwrap();
                assert_eq!(format!("{index:?}"), format!("{whole:?}"), "{archive:?}");
            }
            // A refusal is the same, and so are the names a format leaves in clear.
            let answer = |internal: &str, tried: Option<&str>, with_index: bool| match listed(
                internal, tried, with_index,
            ) {
                Ok(listed) => format!("{:?}", listed.entries),
                Err(error) => error.to_string(),
            };
            for with_index in [false, true] {
                let error = answer("absent", password, with_index);
                assert!(error.contains("Archive directory not found"), "{error}");
            }
            for tried in [None, Some("wrong")] {
                if password.is_some() {
                    assert_eq!(
                        answer("", tried, true),
                        answer("", tried, false),
                        "{archive:?} {tried:?}"
                    );
                }
            }
        }
    });
}

/// Writes the archive again in place, under its size and date.
fn rewrite(archive: &Path) {
    let date = fs::metadata(archive).unwrap().modified().unwrap();
    let bytes = fs::read(archive).unwrap();
    fs::write(archive, &bytes).unwrap();
    fs::File::options()
        .write(true)
        .open(archive)
        .unwrap()
        .set_modified(date)
        .unwrap();
}

#[test]
fn the_folders_and_the_tree_of_an_unchanged_archive_start_no_worker() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archives: Vec<_> = fixtures(temp.path())
            .into_iter()
            .map(|(archive, name, _)| (archive, name.split('/').next().unwrap()))
            .collect();
        settle();
        for (archive, folder) in &archives {
            let (root, nested) = (alone(archive, ""), alone(archive, folder));
            assert!(without_workers(|| list(archive, "")).is_err());
            assert_eq!(text(list(archive, "")), format!("{root:?}"));
            without_workers(|| {
                assert_eq!(text(list(archive, "")), format!("{root:?}"));
                assert_eq!(text(list(archive, folder)), format!("{nested:?}"));
                assert!(tree(archive).unwrap().len() >= nested.len());
                let absent = list(archive, "absent").unwrap_err().to_string();
                assert!(absent.contains("Archive directory not found"), "{absent}");
            });
            let kept = without_workers(|| text(tree(archive)));
            rewrite(archive);
            assert!(without_workers(|| list(archive, "")).is_err());
            assert!(without_workers(|| tree(archive)).is_err());
            // The tree read by a worker is the one the index gave.
            assert_eq!(text(tree(archive)), kept);
        }
    });
}

/// Writes `bytes`, of the same size, in the archive's place, then gives the file back all
/// its dates: NTFS lets any program restore the change time too.
#[cfg(target_os = "windows")]
pub(super) fn rewrite_under_its_dates(archive: &Path, bytes: &[u8]) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileBasicInfo, GetFileInformationByHandleEx, SetFileInformationByHandle, FILE_BASIC_INFO,
    };
    const SIZE: u32 = std::mem::size_of::<FILE_BASIC_INFO>() as u32;
    let dates = |file: &fs::File| {
        let mut dates = FILE_BASIC_INFO::default();
        unsafe {
            GetFileInformationByHandleEx(
                HANDLE(file.as_raw_handle()),
                FileBasicInfo,
                (&raw mut dates).cast(),
                SIZE,
            )
        }
        .unwrap();
        dates
    };
    let mut file = fs::File::options()
        .read(true)
        .write(true)
        .open(archive)
        .unwrap();
    assert_eq!(file.metadata().unwrap().len(), bytes.len() as u64);
    let before = dates(&file);
    io::Write::write_all(&mut file, bytes).unwrap();
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&raw const before).cast(),
            SIZE,
        )
    }
    .unwrap();
    drop(file);
    let after = dates(&fs::File::open(archive).unwrap());
    assert_eq!(
        (after.ChangeTime, after.LastWriteTime),
        (before.ChangeTime, before.LastWriteTime)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn an_archive_rewritten_under_all_its_dates_is_read_again() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (archive, other) = (
            temp.path().join("source.zip"),
            temp.path().join("other.zip"),
        );
        super::zip(&archive, "old.txt", b"old", false);
        super::zip(&other, "new.txt", b"new", false);
        settle();
        assert_eq!(names(&list(&archive, "").unwrap()), ["old.txt"]);
        assert!(without_workers(|| list(&archive, "")).is_ok());
        rewrite_under_its_dates(&archive, &fs::read(&other).unwrap());
        assert_eq!(names(&list(&archive, "").unwrap()), ["new.txt"]);
    });
}

/// The index of a large archive is validated once its folder is shown: nothing may hold the
/// file meanwhile.
#[cfg(target_os = "windows")]
#[test]
fn a_large_archive_can_be_renamed_as_soon_as_its_folder_is_shown() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("large.zip");
        let mut writer =
            zip::ZipWriter::new(io::BufWriter::new(fs::File::create(&archive).unwrap()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for index in 0..60_000 {
            writer
                .start_file(format!("folder/{index:06}.txt"), options)
                .unwrap();
        }
        writer.finish().unwrap().into_inner().unwrap();
        settle();
        let renamed = temp.path().join("renamed.zip");
        assert_eq!(list(&archive, "").unwrap().len(), 1);
        fs::rename(&archive, &renamed).unwrap();
        assert_eq!(list(&renamed, "").unwrap().len(), 1);
    });
}

#[test]
fn a_split_rar_keeps_its_index_until_one_of_its_volumes_changes() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let volumes = rar_sets::rar_set(temp.path(), None, false);
        settle();
        let root = text(list(&volumes[0], ""));
        without_workers(|| {
            assert_eq!(text(list(&volumes[0], "")), root);
            assert_eq!(names(&list(&volumes[0], "docs").unwrap()), ["note.txt"]);
        });
        rewrite(&volumes[1]);
        assert!(without_workers(|| list(&volumes[0], "")).is_err());
        assert_eq!(text(list(&volumes[0], "")), root);
    });
}

#[test]
fn an_archive_modified_by_oxyde_is_read_again() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = fixtures(temp.path()).remove(0).0;
        let added = temp.path().join("added.txt");
        fs::write(&added, b"added").unwrap();
        let steps: [(&dyn Fn(), &[&str]); 4] = [
            (
                &|| {
                    FileOperationManager::perform_copy(
                        &operation(FileOpType::Copy),
                        vec![added.clone()],
                        Some(archive.clone()),
                        false,
                        None,
                    )
                    .unwrap()
                },
                &["added.txt", "docs"],
            ),
            (
                &|| {
                    oxyde_archive::commands::archive::create_archive_directory_with_quality(
                        &archive.join("created"),
                        "fast",
                    )
                    .unwrap()
                },
                &["added.txt", "created", "docs"],
            ),
            (
                &|| {
                    FileOperationManager::perform_delete(
                        &operation(FileOpType::Delete),
                        vec![archive.join("added.txt")],
                    )
                    .unwrap()
                },
                &["created", "docs"],
            ),
            (
                &|| {
                    fs::remove_file(&archive).unwrap();
                    FileOperationManager::perform_compress(
                        &operation(FileOpType::Compress),
                        vec![added.clone()],
                        Some(archive.clone()),
                    )
                    .unwrap()
                },
                &["added.txt"],
            ),
        ];
        for (change, expected) in steps {
            settle();
            list(&archive, "").unwrap();
            assert!(without_workers(|| list(&archive, "")).is_ok());
            change();
            // Its names are out of memory at once, before any listing compares the stamps.
            assert!(!index_held_for_tests(&archive), "{expected:?}");
            assert!(without_workers(|| list(&archive, "")).is_err());
            assert_eq!(names(&list(&archive, "").unwrap()), expected);
        }
    });
}

#[test]
fn names_read_with_a_password_need_it_again_once_forgotten_or_changed() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("secret.rar");
        let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50)
            .password(Some(b"right".to_vec()))
            .header_encryption(true);
        builder
            .add_bytes(b"note.txt".to_vec(), b"secret".to_vec(), None, None)
            .unwrap();
        fs::write(&archive, builder.to_bytes().unwrap()).unwrap();
        settle();
        let secret = |text: &str| ArchiveSecret::new(text.into()).unwrap();
        let refusal = |result: Result<Vec<FileEntry>, CommandError>| {
            ArchivePasswordFailure::from_message(&result.unwrap_err().to_string())
        };
        remember(&archive, secret("right"));
        assert_eq!(names(&list(&archive, "").unwrap()), ["note.txt"]);
        assert!(without_workers(|| list(&archive, "")).is_ok());

        forget(&archive);
        assert_eq!(
            refusal(list(&archive, "")),
            Some(ArchivePasswordFailure::Required)
        );
        remember(&archive, secret("wrong"));
        assert!(verify_archive_password(&archive).is_err());
        assert_eq!(
            refusal(list(&archive, "")),
            Some(ArchivePasswordFailure::Wrong)
        );
        assert_eq!(refusal(tree(&archive)), Some(ArchivePasswordFailure::Wrong));
        remember(&archive, secret("right"));
        assert!(list(&archive, "").is_ok());
        forget(&archive);
    });
}

#[test]
fn selecting_an_archive_again_checks_its_password_without_a_worker() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (clear, closed) = (temp.path().join("a.zip"), temp.path().join("b.zip"));
        for (path, password) in [(&clear, None), (&closed, Some("right"))] {
            let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            let options = match password {
                Some(password) => options.with_aes_encryption(zip::AesMode::Aes256, password),
                None => options,
            };
            zip.start_file("note.txt", options).unwrap();
            io::Write::write_all(&mut zip, b"content").unwrap();
            zip.finish().unwrap();
        }
        settle();
        let refusal = |archive: &Path| {
            let error = verify_archive_password(archive).err()?;
            ArchivePasswordFailure::from_message(&error.to_string())
        };
        for (archive, expected) in [
            (&clear, None),
            (&closed, Some(ArchivePasswordFailure::Required)),
        ] {
            list(archive, "").unwrap();
            assert_eq!(refusal(archive), expected);
            assert!(index_held_for_tests(archive));
            assert_eq!(without_workers(|| refusal(archive)), expected);
        }
        remember(&closed, ArchiveSecret::new("wrong".into()).unwrap());
        assert_eq!(refusal(&closed), Some(ArchivePasswordFailure::Wrong));
        remember(&closed, ArchiveSecret::new("right".into()).unwrap());
        list(&closed, "").unwrap();
        verify_archive_password(&closed).unwrap();
        without_workers(|| verify_archive_password(&closed)).unwrap();
        forget(&closed);
        // A format without passwords never needs one.
        let plain = temp.path().join("c.tar");
        fs::write(&plain, []).unwrap();
        without_workers(|| verify_archive_password(&plain)).unwrap();
    });
}

#[test]
fn a_cancelled_listing_keeps_nothing_and_an_archive_without_index_still_lists() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = fixtures(temp.path()).remove(0).0;
        // Two members of one name: an index refuses them, a folder shows the last.
        let twice = temp.path().join("twice.tar");
        let mut tar = tar::Builder::new(fs::File::create(&twice).unwrap());
        for size in [1u64, 2] {
            let mut header = tar::Header::new_gnu();
            header.set_size(size);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "note.txt", io::repeat(b'a').take(size))
                .unwrap();
        }
        tar.finish().unwrap();
        drop(tar);
        settle();

        let calls = std::cell::Cell::new(0);
        let cancelled = |after: u32| {
            calls.set(0);
            list_archive_contents_checked(
                archive.to_string_lossy().into_owned(),
                String::new(),
                &|| {
                    calls.set(calls.get() + 1);
                    if calls.get() > after {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "left"));
                    }
                    Ok(())
                },
            )
        };
        for after in [0, 1, 2] {
            assert!(cancelled(after).is_err());
            assert!(without_workers(|| list(&archive, "")).is_err());
        }
        list(&archive, "").unwrap();
        assert!(without_workers(|| list(&archive, "")).is_ok());
        assert!(cancelled(0).is_err());

        for _ in 0..2 {
            let entries = list(&twice, "").unwrap();
            assert_eq!((entries.len(), entries[0].size), (1, 2));
            assert!(without_workers(|| list(&twice, "")).is_err());
        }
    });
}

#[test]
fn simultaneous_requests_for_one_archive_all_answer() {
    let _slot = slot();
    let temp = tempfile::tempdir().unwrap();
    let archive = fixtures(temp.path()).remove(0).0;
    settle();
    let (sender, receiver) = std::sync::mpsc::channel();
    for index in 0..6 {
        let (archive, sender): (PathBuf, _) = (archive.clone(), sender.clone());
        std::thread::spawn(move || {
            let found = native(|| match index % 3 {
                0 => list(&archive, "").unwrap().len(),
                1 => list(&archive, "docs").unwrap().len(),
                _ => tree(&archive).unwrap().len(),
            });
            sender.send(found).unwrap();
        });
    }
    for _ in 0..6 {
        let found = receiver
            .recv_timeout(Duration::from_secs(90))
            .expect("requests must not deadlock");
        assert_eq!(found, 1);
    }
}
