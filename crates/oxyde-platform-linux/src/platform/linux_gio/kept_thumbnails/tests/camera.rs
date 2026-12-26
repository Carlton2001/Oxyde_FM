use super::*;
use crate::platform::linux_gio::{device_mounts, fuse_root};

#[test]
fn only_a_camera_keeps_thumbnails() {
    let root = fuse_root().unwrap();
    for elsewhere in [
        PathBuf::from("/videos/IMG_1.MOV"),
        root.join("mtp:host=Google_Pixel_7/DCIM/a.mp4"),
        root.join("afc:host=0123/DCIM/100APPLE/IMG_1.MOV"),
    ] {
        assert!(of(&elsewhere).is_none(), "{}", elsewhere.display());
    }
}

/// With an iPhone showing its photos:
/// `cargo test -p oxyde-platform-linux --lib kept_thumbnails -- --ignored --nocapture`.
#[test]
#[ignore = "needs an iPhone plugged in"]
fn an_iphone_gives_the_thumbnails_of_its_videos() {
    let mounts = device_mounts();
    let camera = mounts.iter().find(|mount| mount.uri.starts_with("gphoto2"));
    let folders = std::fs::read_dir(&camera.expect("no iPhone").path).unwrap();
    let videos = folders
        .flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap())
        .map(|file| file.unwrap().path())
        .filter(|file| file.extension().is_some_and(|extension| extension == "MOV"));
    let started = std::time::Instant::now();
    let (mut given, mut bytes) = (0, 0);
    for video in videos {
        let kept = of(&video).unwrap().unwrap();
        let picture = std::fs::read(kept.path()).unwrap();
        assert!(picture.starts_with(&[0xff, 0xd8]), "{}", video.display());
        let path = kept.path().to_path_buf();
        drop(kept);
        assert!(!path.exists());
        given += 1;
        bytes += picture.len();
    }
    println!("{given} thumbnails, {bytes} bytes, {:?}", started.elapsed());
    assert!(given > 0);
}
