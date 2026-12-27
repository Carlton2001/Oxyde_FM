//! A real encrypted disk, with UDisks2: `OXYDE_TEST_LUKS` names the device,
//! `OXYDE_TEST_LUKS_PASSWORD` its password (`correct horse` by default),
//! `OXYDE_TEST_LUKS_PIM` its PIM if it has one, `OXYDE_TEST_LUKS_HIDDEN` asks for the hidden
//! VeraCrypt volume, and `OXYDE_TEST_LUKS_MEDIA` tells the kind of disk that must be found.
use super::*;

fn locked(device: &str) -> Option<UnmountedVolume> {
    LinuxVolumes
        .unmounted()
        .into_iter()
        .find(|volume| volume.device.as_deref() == Some(device))
}

fn drive(path: &str) -> DriveInfo {
    LinuxVolumes
        .list(false)
        .into_iter()
        .find(|drive| drive.path == path)
        .expect("the unlocked volume is listed")
}

#[test]
#[ignore = "needs UDisks2, an encrypted disk to unlock and the right to do it"]
fn an_encrypted_disk_unlocks_opens_and_locks_again() {
    let device = std::env::var("OXYDE_TEST_LUKS").unwrap();
    let media = std::env::var("OXYDE_TEST_LUKS_MEDIA").unwrap();
    let password =
        std::env::var("OXYDE_TEST_LUKS_PASSWORD").unwrap_or_else(|_| "correct horse".into());
    let options = VeraCryptOptions {
        pim: std::env::var("OXYDE_TEST_LUKS_PIM").map_or(0, |pim| pim.parse().unwrap()),
        hidden: std::env::var_os("OXYDE_TEST_LUKS_HIDDEN").is_some(),
    };
    let volume = locked(&device).expect("the encrypted disk is listed");
    println!("{volume:?}");
    assert!(volume.locked);
    assert_eq!(volume.media_type.as_deref(), Some(media.as_str()));
    let started = std::time::Instant::now();
    let refused = LinuxVolumes.unlock(&volume.id, "wrong", options);
    println!("wrong password: {refused:?} in {:?}", started.elapsed());
    assert!(matches!(refused, Err(VolumeError::WrongPassword)));
    assert!(locked(&device).is_some_and(|volume| volume.locked));

    let started = std::time::Instant::now();
    let path = LinuxVolumes.unlock(&volume.id, &password, options).unwrap();
    println!("unlocked at {path} in {:?}", started.elapsed());
    let mounted = drive(&path);
    println!("{mounted:?}");
    assert_eq!(mounted.media_type.as_deref(), Some(media.as_str()));
    assert!(!mounted.locked);
    assert_eq!(
        LinuxVolumes.is_internal_ssd(std::path::Path::new(&path)),
        media == "SSD"
    );
    assert!(std::fs::read_dir(&path).unwrap().count() > 0);
    // The unlocked volume takes the place of the locked one.
    assert!(locked(&device).is_none());

    LinuxVolumes.unmount(&path).unwrap();
    if !mounted.device.unwrap().starts_with("/dev/mapper/") {
        // An LVM volume: the system keeps those of the disk started, which bars locking it.
        println!("{:?}", LinuxVolumes.unmounted());
        return assert!(locked(&device).is_none());
    }
    assert!(locked(&device).is_some_and(|volume| volume.locked));
    let path = LinuxVolumes.unlock(&volume.id, &password, options).unwrap();
    let offered = LinuxVolumes.actions(&drive(&path));
    println!("{offered:?}");
    if offered.eject {
        LinuxVolumes.eject(&path).unwrap();
        println!("after ejection: {:?}", locked(&device));
    } else {
        LinuxVolumes.unmount(&path).unwrap();
    }
    assert!(!std::path::Path::new(&path).exists());
}
