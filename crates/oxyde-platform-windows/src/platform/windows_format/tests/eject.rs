use crate::platform::{Platform, VolumeError};

#[test]
#[ignore = "mounts the disc image OXYDE_TEST_ISO names for a few seconds; run by hand"]
fn a_disc_is_ejected_once_nobody_reads_it() {
    let image = std::env::var("OXYDE_TEST_ISO").unwrap();
    let volumes = crate::platform::windows_impl::WindowsPlatform.volumes();
    let root = volumes.mount_disk_image(&image).unwrap().remove(0);
    let drives = volumes.list(true);
    let drive = drives.iter().find(|drive| drive.path == root).unwrap();
    let actions = volumes.actions(drive);
    assert!(actions.eject && !actions.format);
    let file = std::fs::read_dir(&root).unwrap().flatten().next().unwrap();
    let reader = std::fs::File::open(file.path()).unwrap();
    let refused = volumes.eject(&root);
    drop(reader);
    let ejected = volumes.eject(&root);
    let left = std::path::Path::new(&root).exists();
    let _ = volumes.unmount_disk_image(&image);
    assert!(matches!(&refused, Err(VolumeError::Busy(_))), "{refused:?}");
    assert!(ejected.is_ok() && !left, "{ejected:?}, still there: {left}");
}
