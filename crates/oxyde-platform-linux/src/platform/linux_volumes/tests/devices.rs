use super::*;
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

type Volume = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
    &'static str,
    &'static str,
    HashMap<String, String>,
    &'static str,
    HashMap<String, OwnedValue>,
);

fn volume(name: &'static str, uri: &'static str, can_mount: bool) -> Volume {
    let node = (
        "unix-device".to_string(),
        "/dev/bus/usb/001/005".to_string(),
    );
    (
        "0x1",
        name,
        "icon",
        "icon",
        "",
        uri,
        can_mount,
        true,
        "",
        "",
        HashMap::from([node]),
        "",
        HashMap::new(),
    )
}

/// The monitors' answer, whose layout GVfs keeps for its own clients.
#[test]
fn a_monitor_names_the_devices_that_can_be_mounted() {
    let volumes_listed = vec![
        volume("Pixel 7", "mtp://Google_Pixel_7_X/", true),
        volume("Busy", "mtp://Busy/", false),
        volume("Nowhere", "", true),
    ];
    let message = zbus::Message::signal("/a", "a.b", "C")
        .unwrap()
        .build(&(Vec::<String>::new(), volumes_listed, Vec::<String>::new()))
        .unwrap();
    let body = message.body();
    let lists: Structure = body.deserialize().unwrap();
    assert_eq!(
        volumes(&lists),
        [Plugged {
            name: "Pixel 7".into(),
            uri: "mtp://Google_Pixel_7_X/".into(),
            node: Some("/dev/bus/usb/001/005".into()),
        }]
    );
}

#[test]
fn the_program_that_has_a_device_open_is_named() {
    let directory = tempfile::tempdir().unwrap();
    let node = directory.path().join("005");
    let _open = std::fs::File::create(&node).unwrap();
    let own = std::fs::read_to_string("/proc/self/comm").unwrap();
    let holders = holders_of(&node.to_string_lossy());
    assert!(holders.iter().any(|name| name.starts_with(own.trim_end())));
    assert!(holders_of(&directory.path().join("006").to_string_lossy()).is_empty());
}

#[test]
fn a_failure_that_no_program_explains_is_kept_as_it_is() {
    let unknown = VolumeError::Other("Unable to open".into());
    assert_eq!(mount_held("mtp://Nowhere/", unknown.clone()), Err(unknown));
}

#[test]
fn a_device_is_told_from_a_disk() {
    assert!(is_device("mtp://Google_Pixel_7_X/"));
    assert!(!is_device("/org/freedesktop/UDisks2/block_devices/sda1"));
}

#[test]
fn an_iphone_gvfs_announces_is_listed_once() {
    let device = |name: &str, uri: &str| Plugged {
        name: name.into(),
        uri: uri.into(),
        node: None,
    };
    let mut devices = vec![device("Announced", "gphoto2://Apple_Inc._iPhone_1")];
    let phones = vec![
        device("iPhone", "gphoto2://Apple_Inc._iPhone_1/"),
        device("iPhone", "gphoto2://Apple_Inc._iPhone_2/"),
    ];
    add_missing(&mut devices, phones);
    let names: Vec<_> = devices.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(names, ["Announced", "iPhone"]);
}

/// With an iPhone unlocked and trusting this computer, whatever GVfs announces:
/// `cargo test -p oxyde-platform-linux --lib iphone -- --ignored --nocapture`.
#[test]
#[ignore = "needs an iPhone plugged in"]
fn the_photos_of_an_iphone_are_mounted_and_read_only() {
    let phone = apple::plugged().pop().expect("no iPhone");
    println!("{phone:?}");
    for mount in linux_gio::device_mounts() {
        if linux_gio::same_location(&mount.uri, &phone.uri) {
            linux_gio::unmount(&mount.path).unwrap();
        }
    }
    assert!(unmounted().iter().any(|volume| volume.id == phone.uri));
    let path = mount(&phone.uri).unwrap();
    assert!(mounted().iter().any(|drive| drive.path == path));
    assert!(std::fs::read_dir(&path).unwrap().count() > 0);
    let mut protection = WriteProtection::default();
    protect(&mut protection);
    println!("{protection:?}");
    assert_eq!(protection.mounts, [(path.clone(), true)]);
    // As if it had been found locked: a click mounts it anew.
    sharing(|sharing| sharing.insert(PathBuf::from(&path), Sharing::Nothing));
    assert!(unmounted().iter().any(|volume| volume.id == phone.uri));
    assert_eq!(mount(&phone.uri).as_ref(), Ok(&path));
    assert!(!found_empty(Path::new(&path)));
}

/// With a phone sharing its files:
/// `cargo test -p oxyde-platform-linux --lib devices::tests::a_phone -- --ignored --nocapture`.
#[test]
#[ignore = "needs a phone plugged in"]
fn a_phone_is_mounted_and_listed() {
    let plugged = plugged();
    println!("{plugged:?}");
    let phone = plugged.first().expect("no phone");
    for mount in linux_gio::device_mounts() {
        linux_gio::unmount(&mount.path).unwrap();
    }
    assert!(unmounted().iter().any(|volume| volume.id == phone.uri));
    let path = mount(&phone.uri).unwrap();
    println!("{path}");
    let drives = mounted();
    let drive = drives.iter().find(|drive| drive.path == path).unwrap();
    assert_eq!(drive.label, phone.name);
    assert!(!unmounted().iter().any(|volume| volume.id == phone.uri));
    assert!(std::fs::read_dir(&path).unwrap().count() > 0);
}
