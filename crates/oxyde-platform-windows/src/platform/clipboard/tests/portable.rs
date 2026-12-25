use super::parse_portable_files;
use crate::platform::windows_clipboard_write::portable_bytes;

#[test]
fn paths_of_a_phone_come_back_as_they_were_whatever_follows_them() {
    let paths = [
        "mtp://Pixel 7/Internal/DCIM/été 🦀.jpg",
        "mtp://Pixel 7/Internal/a: b?.txt",
        r"C:\Folder\file.txt",
    ]
    .map(String::from);
    let mut bytes = portable_bytes(&paths);
    assert_eq!(parse_portable_files(&bytes), paths);
    bytes.extend_from_slice(&[0, 0, 0xff, 0x7f, 1]);
    assert_eq!(parse_portable_files(&bytes), paths);
    assert!(parse_portable_files(&[]).is_empty());
}
