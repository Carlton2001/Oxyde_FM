use super::{is_network_listing, is_network_place, parent_location};
use oxyde_platform_api::models::DriveInfo;

fn gvfs_mount(path: &str, uri: &str) -> DriveInfo {
    DriveInfo {
        path: path.into(),
        label: String::new(),
        drive_type: "remote".into(),
        total_bytes: 0,
        free_bytes: 0,
        media_type: None,
        physical_id: None,
        remote_path: Some(uri.into()),
        file_system: None,
        volume_bytes: 0,
        volume_id: None,
        device: None,
        disk_model: None,
        locked: false,
    }
}

#[test]
fn up_climbs_folders_and_stops_at_a_root() {
    #[cfg(target_os = "windows")]
    {
        assert_eq!(
            parent_location(r"C:\Users\me", &[]).as_deref(),
            Some(r"C:\Users")
        );
        assert_eq!(parent_location(r"C:\", &[]), None);
        assert_eq!(
            parent_location(r"\\server\share\folder", &[]).as_deref(),
            Some(r"\\server\share\")
        );
    }
    #[cfg(not(target_os = "windows"))]
    {
        assert_eq!(parent_location("/home/me", &[]).as_deref(), Some("/home"));
        assert_eq!(parent_location("/", &[]), None);
        assert_eq!(
            parent_location("smb://nas/data/folder", &[]).as_deref(),
            Some("smb://nas/data")
        );
        assert_eq!(
            parent_location("smb://nas/data", &[]).as_deref(),
            Some("smb://nas")
        );
        assert_eq!(
            parent_location("smb://nas/", &[]).as_deref(),
            Some("__network_vincinity__")
        );
    }
}

#[test]
fn up_stays_in_locations_without_a_folder_above() {
    for path in [
        "trash://",
        r"trash:\\C:\$Recycle.Bin",
        "__network_vincinity__",
        "search://query",
    ] {
        assert_eq!(super::up_location(path, &[]), None, "{path}");
    }
    let folder = if cfg!(target_os = "windows") {
        (r"C:\Users\me", r"C:\Users")
    } else {
        ("/home/me", "/home")
    };
    assert_eq!(super::up_location(folder.0, &[]).as_deref(), Some(folder.1));
}

#[test]
fn up_leads_from_a_gvfs_mount_to_its_server_or_the_neighborhood() {
    let root = if cfg!(target_os = "windows") {
        r"C:\gvfs"
    } else {
        "/run/user/1000/gvfs"
    };
    let share = format!(
        "{root}{}smb-share:server=nas,share=data",
        std::path::MAIN_SEPARATOR
    );
    let host = format!("{root}{}sftp:host=box", std::path::MAIN_SEPARATOR);
    let drives = [
        gvfs_mount(&share, "smb://nas/data/"),
        gvfs_mount(&host, "sftp://box/"),
    ];
    assert_eq!(
        parent_location(&share, &drives).as_deref(),
        Some("smb://nas/")
    );
    assert_eq!(
        parent_location(&host, &drives).as_deref(),
        Some("__network_vincinity__")
    );
    // Inside the mount, and for a kernel mount named by its device, folders climb as usual.
    let inner = format!("{share}{}folder", std::path::MAIN_SEPARATOR);
    assert_eq!(parent_location(&inner, &drives), Some(share.clone()));
    let kernel = [DriveInfo {
        remote_path: Some("//nas/data".into()),
        ..gvfs_mount(&share, "")
    }];
    assert_eq!(parent_location(&share, &kernel).as_deref(), Some(root));
}

#[cfg(target_os = "windows")]
#[test]
fn up_leads_from_a_share_to_its_server_then_to_the_neighborhood() {
    assert_eq!(
        parent_location(r"\\PCS\so39i Agde", &[]).as_deref(),
        Some(r"\\PCS")
    );
    assert_eq!(
        parent_location(r"\\PCS\so39i Agde\", &[]).as_deref(),
        Some(r"\\PCS")
    );
    assert_eq!(
        parent_location(r"\\?\UNC\PCS\share", &[]).as_deref(),
        Some(r"\\PCS")
    );
    assert_eq!(
        parent_location(r"\\PCS", &[]).as_deref(),
        Some("__network_vincinity__")
    );
    assert_eq!(
        parent_location(r"\\PCS\", &[]).as_deref(),
        Some("__network_vincinity__")
    );
    // A WSL distribution has no listable server above it.
    assert_eq!(parent_location(r"\\wsl.localhost\Ubuntu", &[]), None);
}

#[test]
fn up_from_a_gvfs_share_selects_it_in_its_server() {
    let root = if cfg!(target_os = "windows") {
        r"C:\gvfs"
    } else {
        "/run/user/1000/gvfs"
    };
    let share = format!(
        "{root}{}smb-share:port=4445,server=nas,share=data",
        std::path::MAIN_SEPARATOR
    );
    let drives = [gvfs_mount(&share, "smb://nas:4445/data/")];
    // The server lists the share by the URI its mount gives.
    assert_eq!(
        super::share_left_for_server("smb://nas:4445/", &share, &drives).as_deref(),
        Some("smb://nas:4445/data")
    );
    assert_eq!(
        super::share_left_for_server("smb://other/", &share, &drives),
        None
    );
    let inner = format!("{share}{}folder", std::path::MAIN_SEPARATOR);
    assert_eq!(
        super::share_left_for_server("smb://nas:4445/", &inner, &drives),
        None
    );
}

#[test]
fn network_listings_and_places_hold_nothing_to_write_or_copy() {
    for path in ["__network_vincinity__", "::{device}"] {
        assert!(is_network_place(path));
    }
    assert!(is_network_listing("__network_vincinity__"));
    assert!(!is_network_listing("::{device}"));
    for path in ["trash://", "search://query"] {
        assert!(!is_network_listing(path) && !is_network_place(path));
    }
    #[cfg(target_os = "windows")]
    {
        assert!(is_network_listing(r"\\SERVER") && is_network_place(r"\\SERVER\"));
        // A share is a folder: written into once opened, copied from its server.
        assert!(!is_network_listing(r"\\SERVER\share") && !is_network_place(r"\\SERVER\share"));
        assert!(!is_network_place(r"C:\Users"));
        // A phone lists its storages, and only what they hold is copied or written.
        assert!(is_network_listing("mtp://Pixel 7") && is_network_place("mtp://Pixel 7/"));
        let folder = "mtp://Pixel 7/Internal";
        assert!(!is_network_listing(folder) && !is_network_place(folder));
        assert_eq!(
            super::child_path(folder, "a.txt"),
            "mtp://Pixel 7/Internal/a.txt"
        );
        assert_eq!(super::child_path(r"C:\Users", "a.txt"), r"C:\Users\a.txt");
    }
    #[cfg(not(target_os = "windows"))]
    {
        assert!(is_network_listing("smb://server") && is_network_place("smb://server/"));
        // A share reached by URI only: its listing alone can be read.
        assert!(
            !is_network_listing("smb://server/share") && is_network_place("smb://server/share")
        );
        assert!(!is_network_place("/home/me"));
    }
}

#[cfg(target_os = "windows")]
#[test]
fn a_phone_has_nothing_above_it() {
    let up = |path: &str| super::up_location(path, &[]);
    assert_eq!(
        up("mtp://Pixel 7/Stockage interne/DCIM").as_deref(),
        Some("mtp://Pixel 7/Stockage interne")
    );
    assert_eq!(up("mtp://Pixel 7/DCIM").as_deref(), Some("mtp://Pixel 7"));
    assert_eq!(up("mtp://Pixel 7"), None);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn a_mounted_phone_has_nothing_above_it() {
    let folder = "/run/user/1000/gvfs/mtp:host=Pixel";
    let mut phone = gvfs_mount(folder, "mtp://Pixel/");
    phone.drive_type = crate::platform::PORTABLE_DRIVE.into();
    let drives = [phone];
    assert_eq!(super::up_location(folder, &drives), None);
    let storage = format!("{folder}/Internal");
    assert_eq!(
        super::up_location(&storage, &drives).as_deref(),
        Some(folder)
    );
}
