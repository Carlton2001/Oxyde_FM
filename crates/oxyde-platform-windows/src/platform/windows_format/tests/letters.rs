use super::*;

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

#[test]
fn explorer_formats_local_drives_with_a_letter_only() {
    assert_eq!(letter(&drive(r"C:\", "fixed")), Some('C'));
    assert_eq!(letter(&drive(r"e:\", "removable")), Some('E'));
    assert_eq!(letter(&drive("F:", "fixed")), Some('F'));
    assert_eq!(letter(&drive(r"Z:\", "remote")), None);
    assert_eq!(letter(&drive(r"D:\", "cdrom")), None);
    assert_eq!(letter(&drive(r"C:\Mount\Data\", "fixed")), None);
    assert_eq!(letter(&drive(r"\\server\share\", "fixed")), None);
}

#[test]
fn volumes_are_named_by_letter_or_guid() {
    use super::volume::VolumeName;
    let letter = VolumeName::letter('F');
    assert_eq!(letter.device(), r"\\.\F:");
    assert_eq!(letter.dos(), "F:");
    assert_eq!(letter.root(), r"F:\");
    let path = r"\\?\Volume{0a1b2c3d-0000-0000-0000-100000000000}\";
    let guid = VolumeName::guid(path).unwrap();
    assert_eq!(
        guid.device(),
        r"\\.\Volume{0a1b2c3d-0000-0000-0000-100000000000}"
    );
    assert_eq!(guid.dos(), "Volume{0a1b2c3d-0000-0000-0000-100000000000}");
    assert_eq!(guid.root(), path.trim_end_matches('\\'));
    assert_eq!(VolumeName::guid(r"C:\"), None);
}
