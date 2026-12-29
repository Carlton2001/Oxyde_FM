use super::*;

fn drive(path: &str) -> DriveInfo {
    DriveInfo {
        path: path.into(),
        label: String::new(),
        drive_type: "fixed".into(),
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

/// Which of `drives` lacks room when a transfer to `folder` says so.
fn lacking(drives: &[&str], folder: &str, mount: Option<&str>) -> Option<String> {
    let places = Places {
        drives: drives.iter().map(|path| drive(path)).collect(),
        portable_devices: vec![drive("mtp://Pixel 7")],
        ..Default::default()
    };
    let missing = NotEnoughSpace::new(Path::new(folder), 2, 1).mounted(mount.map(Path::new));
    places
        .without_room(&missing)
        .map(|drive| drive.path.clone())
}

#[test]
fn the_drive_without_room_is_the_one_whose_volume_receives_the_files() {
    let phone = lacking(&["/"], "mtp://Pixel 7/Interne/DCIM", None);
    assert_eq!(phone.as_deref(), Some("mtp://Pixel 7"));
    #[cfg(unix)]
    {
        let drives = ["/", "/run/media/me/KEY"];
        let key = lacking(&drives, "/run/media/me/KEY/a", Some("/run/media/me/KEY"));
        assert_eq!(key.as_deref(), Some("/run/media/me/KEY"));
        let home = lacking(&drives, "/home/me", Some("/"));
        assert_eq!(home.as_deref(), Some("/"));
        // The sidebar does not list it.
        assert_eq!(lacking(&drives, "/tmp/a", Some("/tmp")), None);
        // Reached through a link.
        let linked = lacking(&drives, "/home/me/key/a", Some("/run/media/me/KEY"));
        assert_eq!(linked.as_deref(), Some("/run/media/me/KEY"));
        // Every share is below the same mount.
        let share = "/run/user/1000/gvfs/smb-share:server=nas,share=data";
        let served = lacking(
            &["/", share],
            &format!("{share}/a"),
            Some("/run/user/1000/gvfs"),
        );
        assert_eq!(served.as_deref(), Some(share));
    }
    #[cfg(windows)]
    {
        let drives = [r"C:\", r"D:\", r"Z:\"];
        let data = lacking(&drives, r"\\?\D:\Photos", Some(r"\\?\D:\"));
        assert_eq!(data.as_deref(), Some(r"D:\"));
        let junction = lacking(&drives, r"C:\Users\me\Photos", Some(r"D:\"));
        assert_eq!(junction.as_deref(), Some(r"D:\"));
        assert_eq!(lacking(&drives, r"C:\Disk\a", Some(r"C:\Disk\")), None);
        // A letter given to a folder has no volume of its own.
        let letter = lacking(&drives, r"Z:\a", None);
        assert_eq!(letter.as_deref(), Some(r"Z:\"));
    }
}
