use super::deletion_time;

#[test]
fn display_entry_reads_unicode_name_size_and_deletion_time_from_private_fixture() {
    let root = tempfile::tempdir().unwrap();
    let payload = root.path().join("$Rfixture.lnk");
    std::fs::write(&payload, b"payload").unwrap();
    let original = r"C:\Documents\raccourci été.lnk";
    let wide: Vec<u16> = original.encode_utf16().chain(Some(0)).collect();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&2u64.to_le_bytes());
    bytes.extend_from_slice(&7u64.to_le_bytes());
    bytes.extend_from_slice(&(116_444_736_000_000_000u64 + 42_123 * 10_000).to_le_bytes());
    bytes.extend_from_slice(&(wide.len() as u32).to_le_bytes());
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(root.path().join("$Ifixture.lnk"), bytes).unwrap();
    let entry = super::read_entry(payload.clone()).unwrap().unwrap();
    assert_eq!(entry.name, "raccourci été.lnk");
    assert_eq!(entry.original_path, original);
    assert_eq!(entry.path, payload.to_string_lossy());
    assert_eq!(entry.deleted_time, 42_123);
    assert_eq!(entry.size, 7);
    assert!(!entry.is_dir);
    std::fs::remove_file(&payload).unwrap();
    std::fs::create_dir(&payload).unwrap();
    let directory = super::read_entry(payload).unwrap().unwrap();
    assert!(directory.is_dir);
    assert_eq!(directory.size, 0);
}

#[test]
fn an_extension_that_is_not_valid_utf16_keeps_its_item_listed() {
    use std::os::windows::ffi::OsStringExt;
    let root = tempfile::tempdir().unwrap();
    let named = |kind: char| {
        let name: Vec<u16> = format!("${kind}fixture.a").encode_utf16().collect();
        let name = [name.as_slice(), &[0xD800]].concat();
        root.path().join(std::ffi::OsString::from_wide(&name))
    };
    std::fs::write(named('R'), b"payload").unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&2u64.to_le_bytes());
    bytes.extend_from_slice(&7u64.to_le_bytes());
    bytes.extend_from_slice(&116_444_736_000_000_000u64.to_le_bytes());
    let original: Vec<u16> = r"C:\Data\b.a".encode_utf16().chain([0xD800, 0]).collect();
    bytes.extend_from_slice(&(original.len() as u32).to_le_bytes());
    for unit in original {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(named('I'), bytes).unwrap();
    let entry = super::read_entry(named('R')).unwrap().unwrap();
    assert_eq!(entry.name, "b.a\u{FFFD}");
    assert_eq!(entry.size, 7);
}

#[test]
fn invalid_sidecar_requests_fallback_instead_of_publishing_an_invented_name() {
    let root = tempfile::tempdir().unwrap();
    let payload = root.path().join("$Rfixture");
    std::fs::write(&payload, b"payload").unwrap();
    std::fs::write(root.path().join("$Ifixture"), b"truncated").unwrap();
    assert!(super::read_entry(payload).is_err());
}

#[test]
fn filetime_conversion_preserves_milliseconds_and_clamps_pre_epoch() {
    let mut bytes = [0; 24];
    bytes[16..24].copy_from_slice(&(116_444_736_000_000_000u64 + 1_234_567 * 10_000).to_le_bytes());
    assert_eq!(deletion_time(&bytes), Some(1_234_567));
    bytes[16..24].fill(0);
    assert_eq!(deletion_time(&bytes), Some(0));
    assert_eq!(deletion_time(&bytes[..23]), None);
}

#[test]
fn purged_item_is_skipped_instead_of_failing_the_listing() {
    let root = tempfile::tempdir().unwrap();
    let payload = root.path().join("$Rpurged.txt");
    assert!(super::read_entry(payload).unwrap().is_none());
}

#[test]
fn recycled_junction_is_a_folder_read_without_its_target() {
    let root = tempfile::tempdir().unwrap();
    let payload = root.path().join("$Rjunction");
    let target = root.path().join("gone");
    std::fs::create_dir(&target).unwrap();
    crate::platform::windows_reparse_tests::junction(&payload, &target);
    std::fs::remove_dir(&target).unwrap();
    let original = r"C:\Data\link";
    let wide: Vec<u16> = original.encode_utf16().chain(Some(0)).collect();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&2u64.to_le_bytes());
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(&116_444_736_000_000_000u64.to_le_bytes());
    bytes.extend_from_slice(&(wide.len() as u32).to_le_bytes());
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(root.path().join("$Ijunction"), bytes).unwrap();
    let entry = super::read_entry(payload.clone()).unwrap().unwrap();
    std::fs::remove_dir(&payload).unwrap();
    assert!(
        entry.is_dir,
        "Junction with a missing target lost its folder type"
    );
    assert_eq!(entry.size, 0);
}
