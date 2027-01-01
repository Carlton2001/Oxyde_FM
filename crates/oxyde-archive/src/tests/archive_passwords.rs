//! A 7z with encrypted headers lists only with its password, sent on the worker's input.
use crate::models::error::ArchivePasswordFailure;
use crate::models::{CommandError, FileEntry};
use crate::platform::fixtures::listing::*;
use crate::utils::archive_password::{forget, remember, ArchiveSecret};
use std::path::{Path, PathBuf};

fn secret(path: &Path) -> Option<ArchiveSecret> {
    crate::utils::archive_password::for_archive(path)
}

fn worker() -> PathBuf {
    crate::platform::fixtures::ArchiveWorkers::from_env().list
}

fn refusal(result: Result<Vec<FileEntry>, CommandError>) -> Option<ArchivePasswordFailure> {
    ArchivePasswordFailure::from_message(&result.unwrap_err().to_string())
}

#[test]
fn encrypted_seven_zip_headers_list_with_the_remembered_password() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    std::fs::create_dir_all(source.join("docs")).unwrap();
    std::fs::write(source.join("docs/note.txt"), b"safe").unwrap();
    let archive = directory.path().join("locked.7z");
    sevenz_rust2::compress_to_path_encrypted(&source, &archive, "correct horse".into()).unwrap();
    check_passwords(&archive, true);
}

fn check_passwords(archive: &Path, encrypted_headers: bool) {
    let verified = || {
        verify_in(
            &worker(),
            archive,
            secret(archive).as_ref(),
            DEADLINE,
            &|| Ok(()),
        )
        .err()
        .and_then(|error| ArchivePasswordFailure::from_message(&error.to_string()))
    };
    if encrypted_headers {
        assert_eq!(
            refusal(list_in(
                &worker(),
                archive,
                secret(archive).as_ref(),
                "",
                DEADLINE,
                &|| Ok(())
            )),
            Some(ArchivePasswordFailure::Required)
        );
    }
    assert_eq!(verified(), Some(ArchivePasswordFailure::Required));
    remember(archive, ArchiveSecret::new("wrong".into()).unwrap());
    if encrypted_headers {
        assert_eq!(
            refusal(list_in(
                &worker(),
                archive,
                secret(archive).as_ref(),
                "",
                DEADLINE,
                &|| Ok(())
            )),
            Some(ArchivePasswordFailure::Wrong)
        );
    }
    assert_eq!(verified(), Some(ArchivePasswordFailure::Wrong));
    remember(archive, ArchiveSecret::new("correct horse".into()).unwrap());
    verify_in(
        &worker(),
        archive,
        secret(archive).as_ref(),
        DEADLINE,
        &|| Ok(()),
    )
    .unwrap();
    let nested = list_in(
        &worker(),
        archive,
        secret(archive).as_ref(),
        "docs",
        DEADLINE,
        &|| Ok(()),
    )
    .unwrap();
    assert_eq!(nested[0].name, "note.txt");
    let all = index_in(
        &worker(),
        archive,
        secret(archive).as_ref(),
        DEADLINE,
        &|| Ok(()),
    )
    .unwrap();
    assert!(all
        .iter()
        .any(|entry| Path::new(&entry.path) == archive.join("docs/note.txt")));
    forget(archive);
}

#[test]
fn rar_lists_in_the_worker_and_its_encrypted_headers_need_the_password() {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("locked.rar");
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50)
        .password(Some(b"correct horse".to_vec()))
        .header_encryption(true);
    builder
        .add_bytes(b"docs/note.txt".to_vec(), b"safe".to_vec(), None, None)
        .unwrap();
    std::fs::write(&archive, builder.to_bytes().unwrap()).unwrap();
    assert_eq!(
        refusal(list_in(
            &worker(),
            &archive,
            secret(&archive).as_ref(),
            "",
            DEADLINE,
            &|| Ok(())
        )),
        Some(ArchivePasswordFailure::Required)
    );
    remember(&archive, ArchiveSecret::new("wrong".into()).unwrap());
    assert_eq!(
        refusal(list_in(
            &worker(),
            &archive,
            secret(&archive).as_ref(),
            "",
            DEADLINE,
            &|| Ok(())
        )),
        Some(ArchivePasswordFailure::Wrong)
    );
    assert!(verify_in(
        &worker(),
        &archive,
        secret(&archive).as_ref(),
        DEADLINE,
        &|| Ok(())
    )
    .is_err());
    remember(
        &archive,
        ArchiveSecret::new("correct horse".into()).unwrap(),
    );
    assert_eq!(
        list_in(
            &worker(),
            &archive,
            secret(&archive).as_ref(),
            "docs",
            DEADLINE,
            &|| Ok(())
        )
        .unwrap()[0]
            .name,
        "note.txt"
    );
    assert!(verify_in(
        &worker(),
        &archive,
        secret(&archive).as_ref(),
        DEADLINE,
        &|| Ok(())
    )
    .is_ok());
    let all = index_in(
        &worker(),
        &archive,
        secret(&archive).as_ref(),
        DEADLINE,
        &|| Ok(()),
    )
    .unwrap();
    assert!(all
        .iter()
        .any(|entry| Path::new(&entry.path) == archive.join("docs/note.txt")));
    forget(&archive);
}

#[test]
fn encrypted_zip_verification_distinguishes_missing_and_wrong_secrets() {
    use std::io::Write;
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("locked.zip");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    writer
        .add_directory("docs/", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer
        .start_file(
            "docs/note.txt",
            zip::write::SimpleFileOptions::default()
                .with_aes_encryption(zip::AesMode::Aes256, "correct horse"),
        )
        .unwrap();
    writer.write_all(b"safe").unwrap();
    drop(writer.finish().unwrap());
    check_passwords(&archive, false);
}
