use super::*;

#[test]
fn default_units_follow_windows() {
    assert_eq!(default_cluster(FileSystem::Fat32, 16 * GIB - MIB), 8192);
    assert_eq!(default_cluster(FileSystem::Fat32, 4 * GIB), 4096);
    assert_eq!(default_cluster(FileSystem::Fat32, 128 * GIB), 32768);
    assert_eq!(default_cluster(FileSystem::ExFat, 16 * GIB), 32768);
    assert_eq!(default_cluster(FileSystem::ExFat, 64 * GIB), 131_072);
    assert_eq!(default_cluster(FileSystem::Ntfs, 64 * GIB), 4096);
}

#[test]
fn fat32_units_keep_its_cluster_count() {
    // 16 GB: 512-byte clusters would count more than FAT32 can.
    let sizes = cluster_sizes(FileSystem::Fat32, 16 * GIB);
    assert_eq!(sizes.first(), Some(&512));
    let sizes = cluster_sizes(FileSystem::Fat32, 140 * GIB);
    assert_eq!(sizes.first(), Some(&1024));
    let sizes = cluster_sizes(FileSystem::Fat32, 512 * GIB);
    assert_eq!(sizes.first(), Some(&2048));
    // 64 MB with 64 KiB clusters would count too few.
    let sizes = cluster_sizes(FileSystem::Fat32, 64 * MIB);
    assert_eq!(sizes, vec![512]);
    assert!(!FileSystem::Fat32.fits(16 * MIB));
    assert!(FileSystem::ExFat.fits(16 * MIB));
}

#[test]
fn presets_follow_the_fields() {
    assert_eq!(Usage::of(FileSystem::ExFat, None), Usage::Universal);
    assert_eq!(Usage::of(FileSystem::Fat32, None), Usage::Devices);
    assert_eq!(Usage::of(FileSystem::Ntfs, Some(4096)), Usage::Custom);
    assert_eq!(Usage::initial(16 * GIB), Usage::Devices);
    assert_eq!(Usage::initial(64 * GIB), Usage::Universal);
}

#[test]
fn labels_follow_each_format() {
    assert_eq!(
        check_label(FileSystem::Fat32, "Clé usb  "),
        Ok("CLÉ USB".into())
    );
    assert_eq!(
        check_label(FileSystem::Fat32, "a.b"),
        Err(LabelProblem::Character('.'))
    );
    assert_eq!(
        check_label(FileSystem::ExFat, "a.b"),
        Err(LabelProblem::Character('.'))
    );
    assert_eq!(
        check_label(FileSystem::ExFat, "Clé usb"),
        Ok("Clé usb".into())
    );
    assert_eq!(check_label(FileSystem::Ntfs, "a.b"), Ok("a.b".into()));
    assert_eq!(
        check_label(FileSystem::ExFat, "twelve chars"),
        Err(LabelProblem::TooLong { limit: 11 })
    );
    assert_eq!(
        check_label(FileSystem::Ntfs, "twelve chars"),
        Ok("twelve chars".into())
    );
}

#[test]
fn failures_survive_the_status_text() {
    let text = FormatFailure::Busy(Vec::new()).to_string();
    assert_eq!(
        FormatFailure::from_message(&text),
        Some((FormatFailure::Busy(Vec::new()), String::new()))
    );
    let programs = vec!["explorer.exe".to_string(), "notepad.exe".to_string()];
    let text = FormatFailure::Busy(programs.clone()).to_string();
    assert_eq!(
        FormatFailure::from_message(&text).map(|(failure, _)| failure),
        Some(FormatFailure::Busy(programs))
    );
    let text = FormatFailure::Other("disk error".into()).to_string();
    assert_eq!(
        FormatFailure::from_message(&text),
        Some((
            FormatFailure::Other("disk error".into()),
            "disk error".into()
        ))
    );
    let capacity = FormatFailure::Capacity {
        usable: 8 << 30,
        total: 64 << 30,
    };
    assert_eq!(
        FormatFailure::from_message(&capacity.to_string()).map(|(failure, _)| failure),
        Some(capacity)
    );
    assert_eq!(FormatFailure::from_message("Access denied"), None);
}

#[test]
fn a_disk_reset_leaves_a_mebibyte_at_each_end() {
    let disk = 15_502_147_584;
    let (offset, length) = disk_partition(disk);
    assert_eq!(offset, 1 << 20);
    assert_eq!(length % (1 << 20), 0);
    assert!(offset + length <= disk - (1 << 20));
    assert!(offset + length > disk - (2 << 20));
    assert_eq!(disk_partition(1 << 20), (1 << 20, 0));
}

#[test]
fn a_twin_stick_is_not_the_one_shown() {
    // As an earlier elevation request was written, without what identifies the media.
    let request: FormatRequest = serde_json::from_str(
        r#"{"root":"F:\\","disk_number":2,"volume_bytes":1,"file_system":"ExFat",
            "cluster_bytes":null,"label":"","quick":true}"#,
    )
    .unwrap();
    assert!(request.same_volume(Some(7)) && request.same_disk(Some("mbr:00000007")));
    let request = FormatRequest {
        volume_serial: Some(7),
        disk_id: Some("mbr:00000007".into()),
        ..request
    };
    assert!(request.same_volume(Some(7)) && request.same_disk(Some("mbr:00000007")));
    assert!(!request.same_volume(Some(8)) && !request.same_disk(Some("mbr:00000008")));
    assert!(request.same_volume(None) && request.same_disk(None));
}
