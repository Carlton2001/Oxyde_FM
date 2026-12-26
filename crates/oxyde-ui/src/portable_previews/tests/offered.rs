use super::*;

fn file(path: &str) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        size: 4_000_000,
        ..Default::default()
    }
}

#[test]
fn the_files_of_a_device_are_shown_from_what_is_read_of_them() {
    // Linux mounts devices: their files have a path.
    let device = cfg!(target_os = "windows");
    let offered = |name: &str, size: u64| {
        let file = FileEntry {
            size,
            ..file(&format!("mtp://iPhone/Internal Storage/{name}"))
        };
        (has_thumbnail(&file), has_preview(&file))
    };
    const LARGE: u64 = PREVIEW_BYTES + 1;
    assert_eq!(offered("IMG_1.JPG", 4_000_000), (device, device));
    assert_eq!(offered("IMG_1.JPG", LARGE), (device, false));
    assert_eq!(offered("IMG_2.HEIC", 4_000_000), (device, device));
    assert_eq!(offered("IMG_2.DNG", 4_000_000), (device, false));
    assert_eq!(offered("IMG_3.MOV", LARGE), (device, device));
    assert_eq!(offered("song.flac", LARGE), (device, device));
    assert_eq!(offered("ticket.pdf", 4_000_000), (device, device));
    assert_eq!(offered("ticket.pdf", LARGE), (false, false));
    assert_eq!(offered("notes.txt", 4_000), (false, device));
    assert_eq!(offered("setup.apk", 4_000), (false, false));
    let photo = file("C:/photos/IMG_1.JPG");
    assert!(!has_thumbnail(&photo) && !has_preview(&photo));
}

#[test]
fn a_thumbnail_is_made_from_the_least_that_gives_it() {
    use ThumbnailSource::{Cover, Device, Frame, Whole};
    assert_eq!(sources("IMG_1.JPG", 4_000_000, false), [Whole, Device]);
    assert_eq!(sources("IMG_1.JPG", WHOLE_BYTES + 1, false), [Device]);
    assert_eq!(sources("IMG_2.HEIC", 4_000_000, false), [Whole, Device]);
    assert_eq!(sources("IMG_2.DNG", 4_000_000, false), [Device]);
    assert_eq!(sources("IMG_3.MOV", 4_000_000_000, false), [Frame, Device]);
    assert_eq!(sources("IMG_3.MOV", 4_000_000_000, true), [Device]);
    assert_eq!(sources("song.flac", 4_000_000_000, false), [Cover]);
    assert_eq!(sources("ticket.pdf", 4_000_000, false), [Whole]);
    assert!(sources("ticket.pdf", WHOLE_BYTES + 1, false).is_empty());
    assert!(sources("notes.txt", 4_000, false).is_empty());
}

#[test]
fn a_preview_no_longer_awaited_gives_up_its_transfer() {
    let awaited = Awaited::default();
    let cancel = awaited.cancel();
    assert!(!cancel.load(Ordering::Acquire));
    drop(awaited);
    assert!(cancel.load(Ordering::Acquire));
}
