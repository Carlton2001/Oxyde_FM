use super::{has_copy, Arc, AtomicU64, Copying, FileEntry, COUNTED, VIEWED_BYTES};

fn file(path: &str, size: u64) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        size,
        ..Default::default()
    }
}

#[test]
fn what_the_viewer_can_show_of_a_device_goes_through_a_copy() {
    // Linux mounts devices: their files have a path.
    let device = cfg!(target_os = "windows");
    for name in [
        "a.jpg", "a.heic", "a.flac", "a.mp4", "a.mov", "a.pdf", "a.txt", "a.md", "a.docx",
    ] {
        let path = format!("mtp://Pixel 7/Internal/{name}");
        assert_eq!(has_copy(&file(&path, 1)), device, "{name}");
        assert!(!has_copy(&file(&path, VIEWED_BYTES + 1)), "{name}");
        assert!(!has_copy(&file(&format!("C:/files/{name}"), 1)), "{name}");
    }
    for name in ["a.dng", "a.zip", "a.apk", "a"] {
        let path = format!("mtp://Pixel 7/Internal/{name}");
        assert!(!has_copy(&file(&path, 1)), "{name}");
    }
    let folder = FileEntry {
        is_dir: true,
        ..file("mtp://Pixel 7/Internal/photos.jpg", 0)
    };
    assert!(!has_copy(&folder));
}

#[test]
fn a_long_copy_tells_how_far_it_is() {
    let copying = |copied, size| {
        let copied = Arc::new(AtomicU64::new(copied));
        Copying { copied, size }.percent()
    };
    assert_eq!(copying(1024, 4096), None);
    assert_eq!(copying(0, 4 * COUNTED), None);
    assert_eq!(copying(COUNTED, 4 * COUNTED), Some(25));
    // An iPhone that converts a video announces the size of the original.
    assert_eq!(copying(5 * COUNTED, 4 * COUNTED), Some(100));
}
