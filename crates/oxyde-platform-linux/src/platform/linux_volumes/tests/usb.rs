use super::*;

/// The files udev and the kernel keep about USB devices.
pub(in super::super) struct Tree(tempfile::TempDir);

impl Tree {
    pub(in super::super) fn new() -> Self {
        let tree = Self(tempfile::tempdir().unwrap());
        for folder in ["devices", "data"] {
            std::fs::create_dir(tree.0.path().join(folder)).unwrap();
        }
        // An interface: no vendor, no number.
        std::fs::create_dir(tree.0.path().join("devices/1-3:4.0")).unwrap();
        tree
    }

    pub(in super::super) fn plug(&self, port: &str, vendor: &str, minor: u32, properties: &str) {
        let device = self.0.path().join("devices").join(port);
        std::fs::create_dir(&device).unwrap();
        std::fs::write(device.join("idVendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(device.join("dev"), format!("189:{minor}\n")).unwrap();
        let uevent = "DEVTYPE=usb_device\nDEVNAME=bus/usb/001/015\nBUSNUM=001\n";
        std::fs::write(device.join("uevent"), uevent).unwrap();
        let record = self.0.path().join(format!("data/c189:{minor}"));
        std::fs::write(record, format!("I:9998910258\n{properties}G:uaccess\n")).unwrap();
    }

    pub(in super::super) fn plugged(&self) -> Vec<UsbDevice> {
        plugged_in(&self.0.path().join("devices"), &self.0.path().join("data"))
    }
}

#[test]
fn the_node_of_a_device_is_found_by_the_address_of_its_files() {
    let tree = Tree::new();
    tree.plug("1-2", "18d1", 13, "E:ID_SERIAL=Google_Pixel_8_0000\n");
    let node = |uri: &str| node_among(tree.plugged(), uri);
    let pixel = Some(PathBuf::from("/dev/bus/usb/001/015"));
    assert_eq!(node("mtp://Google_Pixel_8_0000/"), pixel);
    assert_eq!(node("mtp://Google%5FPixel_8_0000"), pixel);
    assert_eq!(node("mtp://Google_Pixel_8_0001/"), None);
}
