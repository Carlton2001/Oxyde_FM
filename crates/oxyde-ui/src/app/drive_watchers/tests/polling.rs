use super::*;
use oxyde_platform_api::models::DriveInfo;

fn drive(path: &str, drive_type: &str) -> DriveInfo {
    DriveInfo {
        path: path.into(),
        label: String::new(),
        drive_type: drive_type.into(),
        total_bytes: 0,
        free_bytes: 0,
        media_type: None,
        physical_id: None,
        remote_path: None,
        file_system: None,
        volume_bytes: 0,
        volume_id: None,
        device: None,
        disk_model: None,
        locked: false,
    }
}

fn polls(path: &str, drives: &[DriveInfo]) -> bool {
    drive_of(path, drives).is_some_and(|drive| crate::platform::platform().volumes().polls(drive))
}

#[::core::prelude::v1::test]
fn only_network_shares_are_polled_on_linux() {
    let drives = [
        drive("/", "fixed"),
        drive("/run/media/user/Data", "fixed"),
        drive("/run/media/user/Key", "removable"),
        drive("/home/user/mnt/share", "remote"),
    ];
    assert_eq!(
        drive_of("/run/media/user/Key/photos", &drives)
            .unwrap()
            .path,
        "/run/media/user/Key"
    );
    assert_eq!(drive_of("/home/user/Documents", &drives).unwrap().path, "/");
    for path in [
        "/",
        "/home/user/Documents",
        "/run/media/user/Data/Tests",
        "/run/media/user/Key/photos",
    ] {
        assert!(!polls(path, &drives), "{path}");
    }
    assert!(polls("/home/user/mnt/share", &drives));
    assert!(polls("/home/user/mnt/share/docs", &drives));
    assert!(!polls("/home/user/mnt/shared", &drives));
}

#[::core::prelude::v1::test]
fn a_disc_taken_out_or_replaced_is_told_from_one_just_read() {
    let disc = |label: &str, file_system: Option<&str>| DriveInfo {
        label: label.into(),
        file_system: file_system.map(str::to_owned),
        ..drive("/disc", "cdrom")
    };
    let empty = [disc("Local Disk", None)];
    let first = [disc("FIRST", Some("UDF"))];
    let second = [disc("SECOND", Some("UDF"))];
    assert_eq!(changed_discs(&first, &empty), ["/disc"]);
    assert_eq!(changed_discs(&first, &second), ["/disc"]);
    assert!(changed_discs(&empty, &first).is_empty());
    assert!(changed_discs(&first, &first).is_empty());
    // Gone with its drive, as an image unmounted: `missing_roots` tells it.
    assert!(changed_discs(&first, &[]).is_empty());
}
