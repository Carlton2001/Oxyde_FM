use super::*;

struct Tree(tempfile::TempDir);

impl Tree {
    fn new() -> Self {
        let tree = Self(tempfile::tempdir().unwrap());
        for folder in ["devices", "data"] {
            std::fs::create_dir(tree.0.path().join(folder)).unwrap();
        }
        // An interface: no vendor, no number.
        std::fs::create_dir(tree.0.path().join("devices/1-3:4.0")).unwrap();
        tree
    }

    fn plug(&self, port: &str, vendor: &str, minor: u32, properties: &str) {
        let device = self.0.path().join("devices").join(port);
        std::fs::create_dir(&device).unwrap();
        std::fs::write(device.join("idVendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(device.join("dev"), format!("189:{minor}\n")).unwrap();
        let uevent = "DEVTYPE=usb_device\nDEVNAME=bus/usb/001/015\nBUSNUM=001\n";
        std::fs::write(device.join("uevent"), uevent).unwrap();
        let record = self.0.path().join(format!("data/c189:{minor}"));
        std::fs::write(record, format!("I:9998910258\n{properties}G:uaccess\n")).unwrap();
    }

    fn plugged(&self) -> Vec<Plugged> {
        plugged_in(&self.0.path().join("devices"), &self.0.path().join("data"))
    }
}

#[test]
fn an_iphone_bears_the_uri_gvfs_would_give_it() {
    let tree = Tree::new();
    let properties = "E:ID_MODEL=iPhone\nE:ID_MODEL_ID=12a8\nE:ID_SERIAL=Apple_Inc._iPhone_0000\n\
                      E:ID_SERIAL_SHORT=0000\nE:ID_GPHOTO2=1\n";
    tree.plug("1-3", "05ac", 14, properties);
    tree.plug("1-4", "04a9", 15, properties);
    assert_eq!(
        tree.plugged(),
        [Plugged {
            name: "iPhone".into(),
            uri: "gphoto2://Apple_Inc._iPhone_0000/".into(),
            node: Some("/dev/bus/usb/001/015".into()),
        }]
    );
}

#[test]
fn what_gvfs_would_not_mount_as_a_camera_is_left_out() {
    let tree = Tree::new();
    // A keyboard, then a serial number that a URI would not bear as it is.
    tree.plug(
        "1-3",
        "05ac",
        14,
        "E:ID_MODEL=Keyboard\nE:ID_SERIAL=Apple_Keyboard\n",
    );
    let odd = "E:ID_MODEL=iPhone\nE:ID_SERIAL=Apple:1@2\nE:ID_GPHOTO2=1\n";
    tree.plug("1-4", "05ac", 15, odd);
    assert_eq!(tree.plugged(), []);
}

#[test]
fn the_latest_photos_tell_whether_an_iphone_gives_its_originals() {
    let phone = tempfile::tempdir().unwrap();
    let add = |file: &str| {
        let file = phone.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"").unwrap();
    };
    add("202612__/IMG_3.MOV");
    add("202611__/IMG_2.JPG");
    assert!(!keeps_originals(phone.path()));
    add("202610__/IMG_1.HEIC");
    assert!(keeps_originals(phone.path()));
}

/// `cargo test -p oxyde-platform-linux --lib iphone -- --ignored --nocapture`.
#[test]
#[ignore = "needs an iPhone plugged in, and only reads it"]
fn a_mounted_iphone_tells_whether_it_gives_its_originals() {
    let mount = linux_gio::device_mounts()
        .into_iter()
        .find(|mount| linux_gio::iphone_photos(&mount.path).is_some())
        .expect("no iPhone mounted");
    let started = std::time::Instant::now();
    let found = keeps_originals(&mount.path);
    println!("originals: {found}, told in {:?}", started.elapsed());
}
