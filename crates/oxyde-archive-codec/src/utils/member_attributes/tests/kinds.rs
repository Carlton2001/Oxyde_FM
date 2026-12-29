use super::*;

#[test]
fn unix_modes_tell_links_and_devices_from_files() {
    let kind = |mode, size| special(Some(mode), 0x400, false, size);
    assert_eq!(kind(0o120777, 5), Some(Special::SymbolicLink));
    assert_eq!(kind(0o120777, 0), Some(Special::UnreadableLink));
    assert_eq!(kind(0o120777, 4097), Some(Special::UnreadableLink));
    for device in [0o010644, 0o020644, 0o060644, 0o140644] {
        assert_eq!(kind(device, 0), Some(Special::Device));
    }
    // The flags of Windows say nothing beside a Unix mode.
    assert_eq!(kind(0o100644, 24), None);
    assert_eq!(kind(0o644, 24), None);
}

#[test]
fn windows_flags_tell_the_data_of_a_link() {
    assert_eq!(special(None, 0x420, false, 24), Some(Special::WindowsLink));
    assert_eq!(special(None, 0x20, false, 24), None);
    assert_eq!(special(None, 0x400, false, 16 * 1024 + 1), None);
}

#[test]
fn a_linked_folder_is_a_link_unless_it_holds_members() {
    let link = Some(Special::UnreadableLink);
    assert_eq!(special(None, 0x410, true, 0), link);
    assert_eq!(special(None, 0x10, true, 0), None);
    assert_eq!(special(Some(0o040755), 0x410, true, 0), None);
    let entry = |name: &str, special| Entry {
        id: 0,
        name: name.into(),
        directory: false,
        size: 0,
        mode: 0o777,
        modified: None,
        created: None,
        accessed: None,
        special,
    };
    let mut members = [
        entry("Docs/Cloud", link),
        entry("junction", link),
        entry("file-link", link),
        entry("docs/cloud/a.txt", None),
        entry("Docs/Cloud/b.txt", None),
        entry("file-link/c.txt", None),
    ];
    keep_real_folders(&mut members, |index| index < 2);
    assert_eq!((members[0].directory, members[0].special), (true, None));
    assert_eq!((members[1].directory, members[1].special), (false, link));
    assert_eq!((members[2].directory, members[2].special), (false, link));
}

#[test]
fn a_mode_never_gives_more_than_permissions() {
    assert_eq!(permissions(Some(0o104755), false), 0o4755);
    assert_eq!(permissions(None, false), 0o666);
    assert_eq!(permissions(None, true), 0o777);
    assert_eq!(permissions(Some(0o100000), false), 0o666);
    assert_eq!(seven_mode(Some(0o120777 << 16 | 0x8000)), Some(0o120777));
    assert_eq!(seven_mode(Some(0x420)), None);
    assert_eq!(seven_mode(None), None);
}
