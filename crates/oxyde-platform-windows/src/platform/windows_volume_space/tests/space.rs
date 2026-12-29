use super::*;

fn size(total: i64, left_to_user: i64) -> FullSize {
    FullSize {
        total,
        left_to_user,
        free: left_to_user,
        sectors_per_unit: 8,
        bytes_per_sector: 512,
    }
}

#[test]
fn only_numbers_that_can_be_relied_on_are_told() {
    assert_eq!(left(size(1000, 100), false), Some(100 * 4096));
    assert_eq!(left(size(1000, 0), false), Some(0));
    assert_eq!(left(size(1000, 0), true), None);
    assert_eq!(left(size(0, 0), false), None);
    assert_eq!(left(size(1000, 2000), false), None);
    assert_eq!(left(size(1000, -1), false), None);
    assert_eq!(left(FullSize::default(), false), None);
}

#[test]
fn a_folder_tells_the_room_the_system_gives_its_user() {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder = tempfile::tempdir().unwrap();
    let found = space(folder.path()).unwrap();
    let path: Vec<u16> = folder.path().as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) }.unwrap();
    // Other programs write meanwhile.
    assert!(found.free.abs_diff(free) < 4 << 30, "{found:?} {free}");
    let below = folder.path().join("below");
    std::fs::create_dir(&below).unwrap();
    assert_eq!(space(&below).unwrap().volume, found.volume);
    assert!(!found.compresses && !found.keeps_holes);
    assert_eq!(space(&folder.path().join("missing")), None);
}

#[test]
fn a_file_occupies_whole_units() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("file");
    std::fs::write(&file, vec![1; 100_000]).unwrap();
    let occupied = occupied(&file).unwrap();
    assert!((100_000..400_000).contains(&occupied), "{occupied}");
    assert_eq!(super::occupied(&folder.path().join("missing")), None);
}
