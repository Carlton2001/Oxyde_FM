use super::*;

#[test]
fn native_workspace_rejects_changed_provenance_on_the_same_original_object() {
    let _slot = slot();
    use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
    native(|| {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("provenance.zip");
        zip(&archive, "before", b"original", false);
        let original = fs::read(&archive).unwrap();
        fs::write(
            format!("{}:Zone.Identifier", archive.display()),
            b"[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .unwrap();
        let result = with_hook_for_tests(
            |stage, _, archive| {
                if stage == Stage::BeforeOriginalCheck {
                    fs::write(
                        format!("{}:Zone.Identifier", archive.display()),
                        b"[ZoneTransfer]\r\nZoneId=4\r\n",
                    )?;
                }
                Ok(())
            },
            || {
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("after"),
                    "fast",
                )
            },
        );
        assert!(
            oxyde_core::models::error::ArchiveSourceConflict::from_message(
                &result.unwrap_err().to_string()
            )
        );
        assert_eq!(fs::read(&archive).unwrap(), original);
        assert!(fs::read_dir(root.path()).unwrap().all(|item| !item
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with("archive-backup")));
    });
}

#[test]
fn a_changed_archive_keeps_what_its_user_gave_it() {
    use std::os::windows::fs::{FileTimesExt, MetadataExt, OpenOptionsExt};
    const HIDDEN: u32 = 2;
    let _slot = slot();
    native(|| {
        let root = tempfile::tempdir().unwrap();
        let plain = root.path().join("plain.zip");
        zip(&plain, "before", b"original", false);
        let archive = root.path().join("hidden.zip");
        let created = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(HIDDEN)
            .open(&archive)
            .unwrap();
        std::io::Write::write_all(&mut file, &fs::read(&plain).unwrap()).unwrap();
        file.set_times(fs::FileTimes::new().set_created(created))
            .unwrap();
        drop(file);
        let stream = |name: &str| format!("{}:{name}", archive.display());
        let mark = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(stream("notes"), b"mine").unwrap();
        fs::write(stream("Zone.Identifier"), mark).unwrap();
        // Everyone may read it, and nothing comes from its folder any more.
        let done = std::process::Command::new("icacls")
            .arg(&archive)
            .args(["/inheritance:d", "/grant", "*S-1-1-0:R"])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        let rights = || {
            let shown = std::process::Command::new("icacls")
                .arg(&archive)
                .output()
                .unwrap();
            String::from_utf8_lossy(&shown.stdout).into_owned()
        };
        let before = rights();
        oxyde_archive::commands::archive::create_archive_directory_with_quality(
            &archive.join("after"),
            "fast",
        )
        .unwrap();
        assert_ne!(fs::read(&archive).unwrap(), fs::read(&plain).unwrap());
        assert_eq!(rights(), before);
        let metadata = fs::metadata(&archive).unwrap();
        assert_ne!(metadata.file_attributes() & HIDDEN, 0);
        assert_eq!(metadata.created().unwrap(), created);
        assert_eq!(fs::read(stream("notes")).unwrap(), b"mine");
        assert_eq!(fs::read(stream("Zone.Identifier")).unwrap(), mark);
        // The archive, `plain.zip`, and no backup nor working folder.
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    });
}
