use super::*;
use std::os::unix::fs::FileExt;

fn content(file: &File) -> Vec<u8> {
    let mut bytes = vec![0; file.metadata().unwrap().len() as usize];
    file.read_exact_at(&mut bytes, 0).unwrap();
    bytes
}

#[test]
fn a_video_is_received_once_and_its_copy_has_no_name() {
    let camera = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let copies = folder.path().join("copies");
    let (first, second) = (camera.path().join("1.MOV"), camera.path().join("2.MOV"));
    let long = vec![7; (1 << 20) + 3];
    std::fs::write(&first, &long).unwrap();
    std::fs::write(&second, b"second").unwrap();
    let mut last = None;

    let copy = of(&first, &copies, &mut last, || false).unwrap().unwrap();
    assert_eq!(content(&copy), long);
    assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 0);

    // The same video again: nothing is read.
    let again = of(&first, &copies, &mut last, || panic!("read again"));
    assert_eq!(content(&again.unwrap().unwrap()), long);

    let other = of(&second, &copies, &mut last, || false).unwrap().unwrap();
    assert_eq!(content(&other), b"second");
    assert_eq!(last.as_ref().unwrap().path, second);

    // Another video under the same name.
    std::fs::write(&second, b"changed since").unwrap();
    let changed = of(&second, &copies, &mut last, || false).unwrap().unwrap();
    assert_eq!(content(&changed), b"changed since");
}

#[test]
fn a_video_left_or_without_room_has_no_copy_and_a_failing_camera_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("1.MOV");
    std::fs::write(&video, b"video").unwrap();
    let mut last = None;
    assert!(of(&video, folder.path(), &mut last, || true)
        .unwrap()
        .is_none());
    assert!(of(&video, &video, &mut last, || false).unwrap().is_none());
    assert!(place(folder.path(), u64::MAX).is_err());
    assert!(last.is_none());
    let missing = folder.path().join("gone.MOV");
    assert!(of(&missing, folder.path(), &mut last, || false).is_err());
}
