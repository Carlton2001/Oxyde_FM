//! Exercise the real workers through the platform's integration harness.
#[cfg(target_os = "linux")]
use super::confined;
#[cfg(target_os = "windows")]
use super::native as confined;
use super::{operation, FileOpType, FileOperationManager};
use std::{fs, io::Write, path::Path};

#[cfg(target_os = "windows")]
fn check_listing(archive: &Path, member: &str) {
    let entries =
        oxyde_platform_windows::platform::worker_test_support::archive_listing::run_with_secret(
            &crate::built_binary::path("oxyde-archive-list-worker"),
            archive,
            oxyde_archive::utils::archive_password::for_archive(archive).as_ref(),
            "",
            std::time::Duration::from_secs(120),
        )
        .unwrap();
    assert!(entries
        .iter()
        .any(|entry| entry.name == member && !entry.is_dir));
}

#[cfg(target_os = "windows")]
fn check_verification(
    archive: &Path,
    expected: Option<oxyde_core::models::error::ArchivePasswordFailure>,
) {
    use oxyde_core::models::error::ArchivePasswordFailure;
    let result =
        oxyde_platform_windows::platform::worker_test_support::archive_listing::verify_with_secret(
            &crate::built_binary::path("oxyde-archive-list-worker"),
            archive,
            oxyde_archive::utils::archive_password::for_archive(archive).as_ref(),
        );
    match expected {
        None => result.unwrap(),
        Some(kind) => assert_eq!(
            ArchivePasswordFailure::from_message(&result.unwrap_err().to_string()),
            Some(kind)
        ),
    }
}

/// Encrypted ZIP (AES-256) and 7z extract and open only with the remembered password.
pub(super) fn encrypted_archives_extract_and_open_with_their_password() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    use oxyde_core::models::error::ArchivePasswordFailure;
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("locked.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        writer
            .start_file(
                "note.txt",
                zip::write::SimpleFileOptions::default()
                    .with_aes_encryption(zip::AesMode::Aes256, "correct horse"),
            )
            .unwrap();
        writer.write_all(b"secret").unwrap();
        writer.finish().unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("note.txt"), b"secret").unwrap();
        let seven_path = temp.path().join("locked.7z");
        sevenz_rust2::compress_to_path_encrypted(&source, &seven_path, "correct horse".into())
            .unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        for (index, archive) in [zip_path, seven_path].into_iter().enumerate() {
            let target = temp.path().join(format!("output-{index}"));
            let extract = |target: &Path| {
                FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![archive.clone()],
                    Some(target.to_path_buf()),
                )
            };
            let refusal = |error: String| ArchivePasswordFailure::from_message(&error);
            let error = extract(&target).unwrap_err();
            assert_eq!(
                refusal(error),
                Some(ArchivePasswordFailure::Required),
                "{archive:?}"
            );
            assert!(!target.join("note.txt").exists());
            #[cfg(target_os = "windows")]
            check_verification(&archive, Some(ArchivePasswordFailure::Required));
            remember(&archive, ArchiveSecret::new("wrong".into()).unwrap());
            #[cfg(target_os = "windows")]
            check_verification(&archive, Some(ArchivePasswordFailure::Wrong));
            assert_eq!(
                refusal(extract(&target).unwrap_err()),
                Some(ArchivePasswordFailure::Wrong),
                "{archive:?}"
            );
            remember(
                &archive,
                ArchiveSecret::new("correct horse".into()).unwrap(),
            );
            #[cfg(target_os = "windows")]
            check_verification(&archive, None);
            #[cfg(target_os = "windows")]
            check_listing(&archive, "note.txt");
            extract(&target).unwrap();
            assert_eq!(fs::read(target.join("note.txt")).unwrap(), b"secret");
            oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
                let cached = oxyde_archive::commands::archive::prepare_archive_file_for_open(
                    &archive.join("note.txt"),
                )
                .unwrap();
                assert_eq!(fs::read(cached).unwrap(), b"secret");
            });
            forget(&archive);
        }
    });
}

/// A protected ZIP or 7z is created encrypted and stays encrypted when Oxyde adds to it.
pub(super) fn protected_archives_are_created_and_rebuilt_encrypted() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    use oxyde_core::models::error::ArchivePasswordFailure;
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("dossier");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("note.txt"), b"original").unwrap();
        let added = temp.path().join("added.txt");
        fs::write(&added, b"copied").unwrap();
        for extension in ["zip", "7z"] {
            let archive = temp.path().join(format!("protected.{extension}"));
            remember(
                &archive,
                ArchiveSecret::new("correct horse".into()).unwrap(),
            );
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
            forget(&archive);
            let target = temp.path().join(format!("back-{extension}"));
            let error = FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(target.clone()),
            )
            .unwrap_err();
            assert_eq!(
                ArchivePasswordFailure::from_message(&error),
                Some(ArchivePasswordFailure::Required),
                "{extension}"
            );
            remember(
                &archive,
                ArchiveSecret::new("correct horse".into()).unwrap(),
            );
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(target.clone()),
            )
            .unwrap();
            assert_eq!(
                fs::read(target.join("dossier/note.txt")).unwrap(),
                b"original",
                "{extension}"
            );
            assert_eq!(
                fs::read(target.join("added.txt")).unwrap(),
                b"copied",
                "{extension}"
            );
            forget(&archive);
        }
    });
}

fn rar(password: Option<&str>, headers: bool, solid: bool) -> Vec<u8> {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50)
        .password(password.map(|value| value.as_bytes().to_vec()))
        .header_encryption(headers)
        .solid(solid);
    builder.add_directory(b"docs".to_vec(), None, None).unwrap();
    builder
        .add_bytes(
            b"docs/note.txt".to_vec(),
            b"secret payload".to_vec(),
            None,
            None,
        )
        .unwrap();
    builder
        .add_bytes(
            b"big.bin".to_vec(),
            (0..400_000u32).map(|value| (value % 253) as u8).collect(),
            None,
            None,
        )
        .unwrap();
    builder
        .add_bytes(b"last.txt".to_vec(), b"tail".to_vec(), None, None)
        .unwrap();
    builder.to_bytes().unwrap()
}

/// RAR is read through `rars` in the worker: extraction, a selected file, and passwords.
pub(super) fn rar_archives_extract_and_open_with_or_without_password() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    use oxyde_core::models::error::ArchivePasswordFailure;
    confined(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        let cases = [
            ("plain.rar", None, false, false),
            ("solid.rar", None, false, true),
            ("content.rar", Some("correct horse"), false, true),
            ("headers.rar", Some("correct horse"), true, false),
        ];
        for (name, password, headers, solid) in cases {
            let archive = temp.path().join(name);
            fs::write(&archive, rar(password, headers, solid)).unwrap();
            let target = temp.path().join(format!("out-{name}"));
            let extract = || {
                FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![archive.clone()],
                    Some(target.clone()),
                )
            };
            if password.is_some() {
                let refusal = ArchivePasswordFailure::from_message(&extract().unwrap_err());
                assert_eq!(refusal, Some(ArchivePasswordFailure::Required), "{name}");
                assert!(!target.join("last.txt").exists(), "{name}");
                #[cfg(target_os = "windows")]
                check_verification(&archive, Some(ArchivePasswordFailure::Required));
                remember(&archive, ArchiveSecret::new("wrong".into()).unwrap());
                #[cfg(target_os = "windows")]
                check_verification(&archive, Some(ArchivePasswordFailure::Wrong));
                assert_eq!(
                    ArchivePasswordFailure::from_message(&extract().unwrap_err()),
                    Some(ArchivePasswordFailure::Wrong),
                    "{name}"
                );
                remember(
                    &archive,
                    ArchiveSecret::new("correct horse".into()).unwrap(),
                );
            }
            #[cfg(target_os = "windows")]
            check_verification(&archive, None);
            #[cfg(target_os = "windows")]
            check_listing(&archive, "last.txt");
            extract().unwrap();
            assert_eq!(
                fs::read(target.join("docs/note.txt")).unwrap(),
                b"secret payload",
                "{name}"
            );
            assert_eq!(
                fs::read(target.join("last.txt")).unwrap(),
                b"tail",
                "{name}"
            );
            assert_eq!(
                fs::read(target.join("big.bin")).unwrap().len(),
                400_000,
                "{name}"
            );
            oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&base, || {
                for (member, expected) in [
                    ("docs/note.txt", &b"secret payload"[..]),
                    ("last.txt", &b"tail"[..]),
                ] {
                    let cached = oxyde_archive::commands::archive::prepare_archive_file_for_open(
                        &archive.join(member),
                    )
                    .unwrap();
                    assert_eq!(fs::read(cached).unwrap(), expected, "{name} {member}");
                }
            });
            forget(&archive);
        }
    });
}
