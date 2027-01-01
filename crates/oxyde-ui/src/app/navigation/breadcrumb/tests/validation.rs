use super::*;
use std::prelude::v1::test;

#[test]
fn delayed_validation_does_not_block_the_executor_and_old_owners_are_rejected() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let validation = tokio::spawn(validate_path_in_background("slow".into(), move |_| {
            started.send(()).unwrap();
            wait.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            TypedLocation::Missing
        }));
        ready.await.unwrap();
        let owner = Owner {
            revision: 1,
            pane: "pane".into(),
            tab: "tab".into(),
            location: "old".into(),
            text: "slow".into(),
        };
        for change in 0..5 {
            let mut current = owner.clone();
            match change {
                0 => current.revision += 1,
                1 => current.pane.push('x'),
                2 => current.tab.push('x'),
                3 => current.location.push('x'),
                _ => current.text.push('x'),
            }
            assert_ne!(current, owner);
        }
        // The current-thread executor keeps servicing timers while is_dir is blocked.
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        assert!(!validation.is_finished());
        release.send(()).unwrap();
        assert_eq!(validation.await.unwrap(), TypedLocation::Missing);
        assert_eq!(
            validate_path_in_background("__network_vincinity__".into(), |_| panic!(
                "virtual root must not access disk"
            ))
            .await,
            TypedLocation::Found
        );
        if cfg!(target_os = "windows") {
            assert_eq!(
                validate_path_in_background(r"\\server".into(), |_| panic!(
                    "UNC server must not access disk"
                ))
                .await,
                TypedLocation::Found
            );
        }
    });
}

#[cfg(target_os = "windows")]
#[test]
fn typed_paths_start_from_the_folder_shown_or_a_drive_root() {
    let shown = r"C:\Users\Me";
    assert_eq!(
        resolved_path("docs", shown).as_deref(),
        Some(r"C:\Users\Me\docs")
    );
    assert_eq!(
        resolved_path(r"..\Public\.", shown).as_deref(),
        Some(r"C:\Users\Public")
    );
    assert_eq!(resolved_path("D:", shown).as_deref(), Some(r"D:\"));
    assert_eq!(resolved_path("D:Data", shown).as_deref(), Some(r"D:\Data"));
    assert_eq!(
        resolved_path(r"E:\Media", shown).as_deref(),
        Some(r"E:\Media")
    );
    assert_eq!(
        resolved_path(r"\\server\share", shown).as_deref(),
        Some(r"\\server\share")
    );
    assert_eq!(resolved_path("docs", "trash://"), None);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn typed_paths_start_from_the_folder_shown() {
    assert_eq!(
        resolved_path("docs", "/home/me").as_deref(),
        Some("/home/me/docs")
    );
    assert_eq!(
        resolved_path("../other/./a", "/home/me").as_deref(),
        Some("/home/other/a")
    );
    assert_eq!(resolved_path("/etc", "/home/me").as_deref(), Some("/etc"));
    assert_eq!(
        resolved_path("sftp://host/dir", "/home/me").as_deref(),
        Some("sftp://host/dir")
    );
    assert_eq!(resolved_path("docs", "trash://"), None);
}

#[test]
fn a_typed_archive_or_folder_in_an_archive_is_a_location() {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("files.zip");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    writer
        .add_directory("inner/", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.finish().unwrap();
    let text = |path: &std::path::Path| path.to_string_lossy().into_owned();
    let exists = |path: &std::path::Path| typed_location(&text(path)) == TypedLocation::Found;
    assert!(exists(directory.path()));
    assert!(exists(&archive));
    assert!(exists(&archive.join("inner")));
    assert!(!exists(&directory.path().join("missing.zip")));
    std::fs::write(directory.path().join("notes.txt"), b"text").unwrap();
    assert!(!exists(&directory.path().join("notes.txt")));
}

#[test]
fn a_server_out_of_reach_is_not_a_wrong_path() {
    let reason = |code| unreachable_reason(&std::io::Error::from_raw_os_error(code));
    // ERROR_BAD_NETPATH; EHOSTDOWN, which a CIFS mount gives once its server stopped.
    let (network, missing) = if cfg!(windows) { (53, 3) } else { (112, 2) };
    assert_eq!(reason(network), Some(Message::SystemErrorNetwork));
    assert_eq!(reason(missing), None);
}
