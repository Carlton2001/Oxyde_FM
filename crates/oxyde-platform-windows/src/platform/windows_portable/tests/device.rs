use super::*;

/// Run by hand with an unlocked phone sharing its files:
/// `cargo test -p oxyde-platform-windows --lib windows_portable -- --ignored --nocapture`.
/// Prints counts and durations, not the names of the files.
#[test]
#[ignore = "needs a phone plugged in"]
fn a_phone_is_listed_down_to_its_photos() {
    let started = std::time::Instant::now();
    let drives = drives();
    println!("{} devices in {:?}", drives.len(), started.elapsed());
    let phone = drives.first().expect("no portable device");
    println!("{}", phone.path);
    let open = |path: &str| {
        let started = std::time::Instant::now();
        let entries = list(path, Default::default()).unwrap();
        println!("{} entries in {:?}", entries.len(), started.elapsed());
        entries
    };
    let storages = open(&phone.path);
    assert!(storages.iter().all(|storage| storage.is_dir));
    let storage = storages.first().expect("the phone shares no storage");
    println!("{}", storage.path);
    let folders = open(&storage.path);
    let dcim = folders.iter().find(|entry| entry.name == "DCIM").unwrap();
    assert!(dcim.is_dir);
    for folder in open(&dcim.path).iter().filter(|entry| entry.is_dir) {
        let files = open(&folder.path);
        let dated = files.iter().filter(|file| file.modified > 0).count();
        let sized = files.iter().filter(|file| file.size > 0).count();
        println!("  {dated} dated, {sized} with a size");
        open(&folder.path);
    }
    assert!(matches!(
        list(
            &format!("{}/no such folder", storage.path),
            Default::default()
        ),
        Err(CommandError::PathNotFound(_))
    ));
    assert!(matches!(
        list("mtp://no such phone", Default::default()),
        Err(CommandError::PathNotFound(_))
    ));
}

/// A folder of the test's own in the phone's downloads, removed with it.
struct Folder {
    device: Box<dyn PortableSession>,
    path: String,
}

impl Folder {
    fn new() -> Self {
        let phone = drives().remove(0).path;
        let mut device = open(&phone).unwrap();
        let storage = device.list(&phone, &AtomicBool::new(false)).unwrap();
        let downloads = portable_path::child(&storage[0].path, "Download");
        const PREFIX: &str = "oxyde-essai-";
        // Those of a run that crashed.
        for left in device.list(&downloads, &AtomicBool::new(false)).unwrap() {
            let number = left.name.strip_prefix(PREFIX);
            if left.is_dir && number.is_some_and(|number| number.parse::<u32>().is_ok()) {
                println!("left by an earlier run: {:?}", device.remove(&left.path));
            }
        }
        let name = format!("{PREFIX}{}", std::process::id());
        device.create_folder(&downloads, &name).unwrap();
        let path = portable_path::child(&downloads, &name);
        Self { device, path }
    }

    fn at(&self, name: &str) -> String {
        portable_path::child(&self.path, name)
    }

    fn names(&mut self) -> Vec<String> {
        let path = self.path.clone();
        let entries = self.device.list(&path, &AtomicBool::new(false)).unwrap();
        let mut names: Vec<_> = entries.into_iter().map(|entry| entry.name).collect();
        names.sort();
        names
    }

    fn write(&mut self, name: &str, size: usize, stop_at: usize) -> io::Result<()> {
        let folder = self.path.clone();
        let mut sent = 0;
        let file = NewPortableFile {
            folder: &folder,
            name,
            size: size as u64,
            modified: Some(1_600_000_000_000),
        };
        self.device.write(&file, &mut |buffer| {
            if sent >= stop_at {
                return Err(session::cancelled());
            }
            let length = buffer.len().min(size - sent);
            for (index, byte) in buffer[..length].iter_mut().enumerate() {
                *byte = ((sent + index) % 251) as u8;
            }
            sent += length;
            Ok(length)
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let path = self.path.clone();
        println!("test folder removed: {:?}", self.device.remove(&path));
    }
}

/// Run by hand like the listing. Writes only in a folder of its own, which it removes.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn a_phone_takes_files_and_gives_them_back() {
    let mut folder = Folder::new();
    println!("free: {:?}", folder.device.free_bytes(&folder.path.clone()));
    let timed = |what: &str, run: &mut dyn FnMut()| {
        let started = std::time::Instant::now();
        run();
        println!("{what} in {:?}", started.elapsed());
    };
    timed("empty file", &mut || {
        folder.write("vide.txt", 0, usize::MAX).unwrap()
    });
    timed("small file", &mut || {
        folder.write("été.txt", 1000, usize::MAX).unwrap()
    });
    const LARGE: usize = 8_000_000;
    timed("8 MB sent", &mut || {
        folder.write("grand.bin", LARGE, usize::MAX).unwrap()
    });
    assert_eq!(
        folder.write("été.txt", 10, usize::MAX).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let entry = folder.device.entry(&folder.at("grand.bin")).unwrap();
    println!("size {} modified {}", entry.size, entry.modified);
    assert_eq!(entry.size, LARGE as u64);

    let path = folder.at("grand.bin");
    timed("8 MB received", &mut || {
        let mut total = 0;
        folder
            .device
            .read(&path, &mut |bytes| {
                for (index, byte) in bytes.iter().enumerate() {
                    assert_eq!(*byte, ((total + index) % 251) as u8);
                }
                total += bytes.len();
                Ok(())
            })
            .unwrap();
        assert_eq!(total, LARGE);
    });
    let browsed = folder.path.clone();
    timed("browsing during a transfer", &mut || {
        let mut listing = None;
        folder
            .device
            .read(&path, &mut |_| {
                listing.get_or_insert_with(|| {
                    let browsed = browsed.clone();
                    std::thread::spawn(move || {
                        let started = std::time::Instant::now();
                        let entries = list(&browsed, Default::default()).unwrap();
                        println!("  {} listed in {:?}", entries.len(), started.elapsed());
                    })
                });
                Ok(())
            })
            .unwrap();
        println!("  transfer done");
        listing.unwrap().join().unwrap();
    });
    timed("reading stopped", &mut || {
        let stopped = folder
            .device
            .read(&path, &mut |_| Err(session::cancelled()))
            .unwrap_err();
        assert_eq!(stopped.kind(), io::ErrorKind::Interrupted);
    });
    timed("sending stopped", &mut || {
        let stopped = folder.write("coupé.bin", LARGE, 3_000_000).unwrap_err();
        assert_eq!(stopped.kind(), io::ErrorKind::Interrupted);
    });
    assert_eq!(folder.names(), ["grand.bin", "vide.txt", "été.txt"]);

    timed("renamed", &mut || {
        let path = folder.at("été.txt");
        folder.device.rename(&path, "hiver.txt").unwrap();
    });
    let taken = folder.device.rename(&folder.at("hiver.txt"), "vide.txt");
    assert_eq!(taken.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    let (path, sub) = (folder.path.clone(), folder.at("dossier"));
    folder.device.create_folder(&path, "dossier").unwrap();
    timed("moved on the device", &mut || {
        println!(
            "  {:?}",
            folder.device.relocate(&folder.at("grand.bin"), &sub)
        );
    });
    println!("{:?}", folder.names());
    let renamed = folder.device.rename(&sub, "autre dossier");
    println!("folder renamed: {renamed:?} {:?}", folder.names());
    timed("file removed", &mut || {
        let path = folder.at("hiver.txt");
        folder.device.remove(&path).unwrap();
        assert_eq!(
            folder.device.entry(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    });
}
