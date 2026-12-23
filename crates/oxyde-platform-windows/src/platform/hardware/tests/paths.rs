use super::*;

#[test]
fn verbatim_drive_and_share_prefixes_keep_their_storage_kind() {
    assert_eq!(plain_path(Path::new(r"\\?\C:\Users")), r"C:\Users");
    assert_eq!(
        plain_path(Path::new(r"\\?\UNC\host\share\x")),
        r"\\host\share\x"
    );
    assert_eq!(plain_path(Path::new(r"D:\data")), r"D:\data");
    assert!(!is_network_path(Path::new(r"\\?\C:\Users")));
    assert!(is_network_path(Path::new(r"\\?\UNC\host\share")));
    assert_eq!(
        is_ssd(Path::new(r"\\?\C:\Users")),
        is_ssd(Path::new(r"C:\Users"))
    );
}

#[test]
fn non_ascii_first_character_is_not_a_drive_letter() {
    assert_eq!(drive_letter(r"c:\x"), Some('C'));
    assert_eq!(drive_letter(r"é:\x"), None);
    assert_eq!(drive_letter("1:"), None);
    assert!(!is_network_path(Path::new(r"é:\x")));
    assert!(!is_ssd(Path::new(r"é:\x")));
    assert_eq!(get_physical_disk_id(Path::new(r"é:\x")), 0);
}

#[test]
fn drive_root_volume_is_named_by_its_letter() {
    assert_eq!(folder_mounted_volume(r"C:\Windows\System32"), None);
    assert_eq!(
        get_physical_disk_id(Path::new(r"C:\Windows\a.txt")),
        get_physical_disk_id(Path::new(r"\\?\C:\Windows\b.txt"))
    );
}

#[test]
fn only_buses_known_to_be_internal_qualify() {
    use windows::Win32::Storage::FileSystem::*;
    for bus in [
        BusTypeNvme,
        BusTypeSata,
        BusTypeAta,
        BusTypeRAID,
        BusTypeUfs,
    ] {
        assert!(is_internal_bus(bus), "{bus:?}");
    }
    for bus in [
        BusTypeUnknown,
        BusTypeScsi,
        BusTypeAtapi,
        BusType1394,
        BusTypeSsa,
        BusTypeFibre,
        BusTypeUsb,
        BusTypeiScsi,
        BusTypeSas,
        BusTypeSd,
        BusTypeMmc,
        BusTypeVirtual,
        BusTypeFileBackedVirtual,
        BusTypeSpaces,
        BusTypeSCM,
        STORAGE_BUS_TYPE(999),
    ] {
        assert!(!is_internal_bus(bus), "{bus:?}");
    }
}

#[test]
fn an_internal_disk_is_read_from_its_volume_and_unknown_paths_are_not_internal() {
    let system = with_device(r"\\.\C:", volume_disks).unwrap();
    assert!(!system.is_empty());
    let system = Path::new(r"C:\Windows");
    assert!(!is_internal_ssd(system) || is_ssd(system));
    assert_eq!(
        is_internal_ssd(system),
        is_internal_ssd(Path::new(r"\\?\C:\Windows"))
    );
    for path in [
        r"\\host\share\a",
        r"\\?\UNC\host\share",
        r"é:\x",
        r"relative",
    ] {
        assert!(!is_internal_ssd(Path::new(path)), "{path}");
    }
}
