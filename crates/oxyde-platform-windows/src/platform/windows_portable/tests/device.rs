use super::*;

#[test]
fn an_iphone_is_known_by_its_vendor() {
    let id = |vendor: &str| format!(r"\\?\usb#{vendor}&pid_12a8&mi_00#7&1#{{6ac27878-a6fa}}");
    assert!(made_by_apple(&id("vid_05ac")));
    assert!(made_by_apple(&id("VID_05AC")));
    assert!(!made_by_apple(&id("vid_18d1")));
}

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

/// Without asking a device that does not exist.
#[test]
fn an_answer_that_came_too_late_serves_the_next_list() {
    let storage = Storage {
        name: "Interne".into(),
        takes: Takes::Files,
    };
    let known = |id: &str| sharing(|sharing| sharing.get(id).cloned());
    learn_late("test: silent phone", 5, Vec::new());
    assert_eq!(known("test: silent phone"), None);
    let signal = Arc::new(ChangeSignal::default());
    wake_with(&signal);
    learn_late("test: late phone", 5, vec![storage.clone()]);
    assert_eq!(signal.value(), 1);
    // An older answer does not replace it.
    learn("test: late phone", 4, Vec::new());
    assert_eq!(known("test: late phone"), Some((5, vec![storage])));
    sharing(|sharing| sharing.remove("test: late phone"));
}

/// The driver keeps the size it first saw, the phone tells the current one.
#[test]
#[ignore = "needs a phone plugged in"]
fn a_phone_tells_the_size_of_its_files() {
    let _com = ComApartment::mta_or_existing().unwrap();
    let id = devices().unwrap().remove(0).id;
    let (mut session, _) = Session::open_fully(&id).unwrap();
    let never = AtomicBool::new(false);
    let storage = session.list(&[], &never).unwrap().remove(0).name;
    let camera = [storage, "DCIM".into(), "Camera".into()];
    let files = session.list(&camera, &never).unwrap();
    let mut told = 0;
    for file in files.iter().filter(|file| !file.is_dir).take(50) {
        let size = session.size_now(&file.id);
        assert!(size.is_none_or(|size| size == file.size), "{size:?}");
        told += usize::from(size.is_some());
    }
    println!("{told} sizes told, {} files", files.len());
    assert!(told > 0);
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

/// Run by hand like the listing, in a folder of its own.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn a_stopped_transfer_spares_the_file_of_another_program() {
    let mut folder = Folder::new();
    assert!(folder.names().is_empty());
    let (path, file) = (folder.path.clone(), folder.at("x.bin"));
    let mut other = open(&path).unwrap();
    let given = NewPortableFile {
        folder: &path,
        name: "x.bin",
        size: 3,
        modified: None,
    };
    let mut left = &b"abc"[..];
    other
        .write(&given, &mut |buffer| io::Read::read(&mut left, buffer))
        .unwrap();
    // The folder was read before: only the phone knows.
    let refused = folder.write("x.bin", 8_000_000, 3_000_000).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
    let mut content = Vec::new();
    let mut receive = |bytes: &[u8]| {
        content.extend_from_slice(bytes);
        Ok(())
    };
    other.read(&file, &mut receive).unwrap();
    assert_eq!(content, b"abc");
}

/// Run by hand like the listing: how long a file takes to go to a folder that fills.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn a_phone_moves_many_files_to_one_folder() {
    let mut folder = Folder::new();
    let path = folder.path.clone();
    folder.device.create_folder(&path, "album").unwrap();
    let album = folder.at("album");
    const FILES: usize = 100;
    for number in 0..FILES {
        folder
            .write(&format!("{number}.bin"), 10, usize::MAX)
            .unwrap();
    }
    for number in 0..FILES {
        let started = std::time::Instant::now();
        let file = folder.at(&format!("{number}.bin"));
        folder.device.relocate(&file, &album).unwrap();
        let moved = portable_path::child(&album, &format!("{number}.bin"));
        assert_eq!(folder.device.entry(&moved).unwrap().size, 10);
        if number % 10 == 0 {
            println!("file {number} moved in {:?}", started.elapsed());
        }
    }
    let left = folder.device.list(&album, &AtomicBool::new(false));
    assert_eq!(left.unwrap().len(), FILES);
}

/// Run by hand, best on a phone just plugged in: Explorer, told of a deletion, has the driver
/// read the whole phone once, and nothing else is answered before the end.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn a_phone_still_answers_after_deletions() {
    let mut folder = Folder::new();
    let path = folder.path.clone();
    for round in 0..5 {
        folder.write("fichier.bin", 100_000, usize::MAX).unwrap();
        folder.device.create_folder(&path, "dossier").unwrap();
        for name in ["fichier.bin", "dossier"] {
            let item = folder.at(name);
            folder.device.remove(&item).unwrap();
        }
        std::thread::sleep(Duration::from_millis(700));
        let started = std::time::Instant::now();
        assert!(folder.names().is_empty(), "a deleted item is still listed");
        println!("round {round} answered in {:?}", started.elapsed());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}

/// Run by hand like the listing, in a folder of its own. Android would delete the file too.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn a_phone_keeps_a_folder_that_still_holds_a_file() {
    let mut folder = Folder::new();
    let path = folder.path.clone();
    folder.device.create_folder(&path, "plein").unwrap();
    let full = folder.at("plein");
    let file = NewPortableFile {
        folder: &full,
        name: "gardé.txt",
        size: 0,
        modified: None,
    };
    folder.device.write(&file, &mut |_| Ok(0)).unwrap();

    let (device, _) = located(&full).unwrap();
    let (mut session, _) = Session::open_fully(&device.id).unwrap();
    let names = portable_path::segments(&full).unwrap().split_off(1);
    let item = session.item(&names, &AtomicBool::new(false)).unwrap();
    let refused = session.remove_quietly(&item).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::DirectoryNotEmpty);
    let kept = session.list(&names, &AtomicBool::new(false)).unwrap();
    assert_eq!(kept.len(), 1);
}

/// The size a JPEG announces, and the orientation its EXIF asks for.
pub(super) fn jpeg(bytes: &[u8]) -> (Option<(u16, u16)>, Option<u16>) {
    let word = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let (mut at, mut orientation) = (2, None);
    while let (Some(marker), Some(length)) = (word(at), word(at + 2)) {
        if marker == 0xffe1 && bytes.get(at + 4..at + 8) == Some(b"Exif") {
            let tiff = at + 10;
            let little = bytes.get(tiff) == Some(&b'I');
            let read = |at: usize| {
                let word = word(at)?;
                Some(if little { word.swap_bytes() } else { word })
            };
            let count = read(tiff + 8).unwrap_or_default() as usize;
            orientation = (0..count)
                .map(|entry| tiff + 10 + 12 * entry)
                .find(|entry| read(*entry) == Some(0x0112))
                .and_then(|entry| read(entry + 8));
        }
        if (0xffc0..=0xffc2).contains(&marker) {
            return (word(at + 7).zip(word(at + 5)), orientation);
        }
        at += 2 + length as usize;
    }
    (None, orientation)
}

/// Run by hand like the listing: what a preview costs, on a few recent photos. Prints sizes
/// and durations, not the names of the files.
#[test]
#[ignore = "needs a phone plugged in"]
fn a_phone_gives_its_thumbnails() {
    for phone in drives() {
        println!("{}", phone.path);
        sharing(|sharing| println!("  {:?}", sharing.values().collect::<Vec<_>>()));
        let folders = |path: &str| -> Vec<FileEntry> {
            let entries = list(path, Default::default()).unwrap();
            entries.into_iter().filter(|entry| entry.is_dir).collect()
        };
        for storage in folders(&phone.path) {
            let mut seen = std::collections::HashMap::<String, usize>::new();
            let shared = folders(&storage.path)
                .into_iter()
                .filter(|folder| ["DCIM", "Pictures", "Download"].contains(&folder.name.as_str()));
            let shared: Vec<_> = shared.collect();
            let inside: Vec<_> = shared
                .iter()
                .flat_map(|folder| folders(&folder.path))
                .collect();
            for folder in shared.iter().chain(&inside) {
                let started = std::time::Instant::now();
                let files = list(&folder.path, Default::default()).unwrap();
                println!("  {} files in {:?}", files.len(), started.elapsed());
                for file in files.iter().filter(|file| !file.is_dir).rev() {
                    let extension = file.name.rsplit('.').next().unwrap_or_default();
                    let known = seen.entry(extension.to_lowercase()).or_default();
                    *known += 1;
                    if *known <= 3 {
                        measure(file);
                    }
                }
            }
            println!("  {seen:?}");
        }
    }
}

fn measure(file: &FileEntry) {
    let extension = file.name.rsplit('.').next().unwrap_or_default();
    let bytes = |content, limit| {
        let mut bytes = Vec::new();
        read(
            &file.path,
            content,
            limit,
            Default::default(),
            &mut |piece| {
                bytes.extend_from_slice(piece);
                Ok(())
            },
        )
        .map(|()| bytes)
    };
    let started = std::time::Instant::now();
    let thumbnail = bytes(PortableContent::Thumbnail, 1 << 21);
    let took = started.elapsed();
    let thumbnail = thumbnail.map(|bytes| (bytes.len(), jpeg(&bytes)));
    println!("    {extension}: {thumbnail:?} in {took:?}");
    let started = std::time::Instant::now();
    let whole = bytes(PortableContent::Whole, 16 << 20);
    let took = started.elapsed();
    let whole = whole.map(|bytes| (bytes.len(), jpeg(&bytes)));
    println!(
        "      listed {} bytes, read {whole:?} in {took:?}",
        file.size
    );
}

/// Run by hand like the listing: a file read by parts holds what a transfer of it holds, and
/// giving up many readings leaves a phone that still answers. Reads only.
#[test]
#[ignore = "needs a phone plugged in"]
fn a_phone_still_answers_after_many_readings_given_up() {
    use std::time::Instant;
    let phone = drives().remove(0);
    let mut files = Vec::new();
    for storage in list(&phone.path, Default::default()).unwrap() {
        for folder in ["Download", "Pictures", "DCIM"] {
            let folder = portable_path::child(&storage.path, folder);
            for entry in list(&folder, Default::default()).unwrap_or_default() {
                if entry.is_dir {
                    files.extend(list(&entry.path, Default::default()).unwrap());
                } else {
                    files.push(entry);
                }
            }
        }
    }
    files.retain(|file| !file.is_dir && file.size > 0);
    files.sort_by_key(|file| std::cmp::Reverse(file.size));
    type Receive<'a> = dyn FnMut(&[u8]) -> io::Result<()> + 'a;
    let digest = |read: &mut dyn FnMut(&mut Receive) -> io::Result<()>| {
        let (started, mut hash, mut size) = (Instant::now(), blake3::Hasher::new(), 0);
        read(&mut |bytes| {
            hash.update(bytes);
            size += bytes.len() as u64;
            Ok(())
        })
        .unwrap();
        let took = started.elapsed();
        (hash.finalize(), size, took)
    };
    let whole = PortableContent::Whole;
    for file in files
        .iter()
        .filter(|file| file.size < 60 << 20)
        .step_by(9)
        .take(8)
    {
        let (device, names) = located(&file.path).unwrap();
        let one = digest(&mut |receive| {
            let (device, names) = (device.id.clone(), names.clone());
            let bytes = worker::ask(device, Default::default(), move |session| {
                let item = session.item(&names, &AtomicBool::new(false))?;
                let mut bytes = Vec::new();
                session.stream(&item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
                    bytes.extend_from_slice(piece);
                    Ok(())
                })?;
                Ok(bytes)
            })?;
            receive(&bytes)
        });
        let parts =
            digest(&mut |receive| read(&file.path, whole, u64::MAX, Default::default(), receive));
        let copied = digest(&mut |receive| open(&file.path)?.read(&file.path, receive));
        println!(
            "{} bytes: {:?} in one transfer, {:?} by parts, {:?} by an operation",
            file.size, one.2, parts.2, copied.2
        );
        assert_eq!((one.0, one.1), (copied.0, copied.1));
        assert_eq!((one.0, one.1), (parts.0, parts.1));
        assert_eq!(parts.1, file.size);
    }
    let (started, mut slowest) = (Instant::now(), Duration::ZERO);
    for (index, file) in files.iter().cycle().take(120).enumerate() {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let wait = Duration::from_millis(index as u64 * 7 % 90);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(wait);
            stop.store(true, Ordering::Release);
        });
        let _ = read(&file.path, whole, u64::MAX, cancel, &mut |_| Ok(()));
        stopper.join().unwrap();
        // What the interface asks next, as when browsing on.
        let next = Instant::now();
        let small = &files[files.len() - 1 - index % 20];
        digest(&mut |receive| read(&small.path, whole, u64::MAX, Default::default(), receive));
        slowest = slowest.max(next.elapsed());
    }
    println!(
        "120 given up in {:?}, the next file after {slowest:?} at most",
        started.elapsed()
    );
}
