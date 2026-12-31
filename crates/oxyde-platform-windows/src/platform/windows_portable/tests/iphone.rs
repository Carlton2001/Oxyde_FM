//! Run by hand, by name, with an iPhone plugged in: they only read. They print counts, sizes
//! and durations, not the names of the files.
use super::super::windows_com::ComApartment;
use super::*;
use std::sync::mpsc::{channel, Sender};
use std::time::Instant;
use windows::core::{implement, Ref, GUID};
use windows::Win32::Devices::PortableDevices::*;

#[implement(IPortableDeviceEventCallback)]
struct Told(Sender<(GUID, Option<String>)>);

impl IPortableDeviceEventCallback_Impl for Told_Impl {
    fn OnEvent(&self, values: Ref<IPortableDeviceValues>) -> windows::core::Result<()> {
        let values = values.ok()?;
        let event = unsafe { values.GetGuidValue(&WPD_EVENT_PARAMETER_EVENT_ID) }?;
        let id = unsafe {
            values
                .GetStringValue(&WPD_OBJECT_ID)
                .and_then(|id| take_string(id))
        };
        let _ = self.0.send((event, id.ok()));
        Ok(())
    }
}

fn iphone() -> Option<Device> {
    let mut devices = devices().unwrap().into_iter();
    devices.find(|device| made_by_apple(&device.id))
}

/// Started before its photos are allowed or it is unlocked, tells what happens then.
#[test]
#[ignore = "needs an iPhone plugged in, which does not show its photos yet"]
fn an_iphone_tells_when_its_photos_show() {
    let _com = ComApartment::mta_or_existing().unwrap();
    let started = Instant::now();
    let (mut hidden, mut shown_for) = (false, None);
    let mut last = String::new();
    while started.elapsed() < Duration::from_secs(1500) {
        let session = iphone().map(|device| Session::open_fully(&device.id));
        let Some(Ok((session, access))) = session else {
            hidden = true;
            let state = "no iPhone that opens".to_string();
            if state != last {
                println!("{:?} {state}", started.elapsed());
                last = state;
            }
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        println!(
            "{:?} open for writing: {}",
            started.elapsed(),
            access == Access::Write
        );
        let (sender, events) = channel();
        let told: IPortableDeviceEventCallback = Told(sender).into();
        let cookie = unsafe {
            session
                .device
                .Advise(0, &told, None::<&IPortableDeviceValues>)
        };
        println!("  listening: {}", cookie.is_ok());
        loop {
            if let Ok((event, id)) = events.recv_timeout(Duration::from_secs(4)) {
                println!("{:?} event {event:?} {id:?}", started.elapsed());
            }
            let never = AtomicBool::new(false);
            let storages = session.children("DEVICE", &never);
            let state = match &storages {
                Ok(storages) => {
                    let inside = storages.iter().map(|storage| {
                        let listed = session.children(&storage.id, &never).map(|all| all.len());
                        let asked = session.request(0x1007, &[u32::MAX, 0, u32::MAX]);
                        (listed, asked.map(|answer| answer.len() / 4))
                    });
                    format!("{:?}", inside.collect::<Vec<_>>())
                }
                Err(error) => format!("{error:?}"),
            };
            if state != last {
                println!("{:?} {state}", started.elapsed());
                last = state;
            }
            let Ok(storages) = storages else { break };
            let filled = storages.iter().any(|storage| {
                let listed = session.children(&storage.id, &never);
                listed.is_ok_and(|all| !all.is_empty())
            });
            hidden |= !filled;
            if filled && hidden {
                let since = *shown_for.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(10) {
                    return;
                }
            }
        }
    }
}

fn extension(name: &str) -> String {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.unwrap_or_default().to_lowercase()
}

/// The photos and videos of the iPhone, from the latest month, with the names leading there.
fn media(session: &mut Session) -> Vec<(Vec<String>, Item)> {
    let never = AtomicBool::new(false);
    let storage = session.list(&[], &never).unwrap().remove(0).name;
    let mut months = session
        .list(std::slice::from_ref(&storage), &never)
        .unwrap();
    months.sort_by(|left, right| right.name.cmp(&left.name));
    let mut found = Vec::new();
    for month in months {
        let folder = vec![storage.clone(), month.name];
        for item in session.list(&folder, &never).unwrap() {
            let mut names = folder.clone();
            names.push(item.name.clone());
            found.push((names, item));
        }
    }
    found
}

fn opened() -> (ComApartment, Session, Access) {
    let com = ComApartment::mta_or_existing().unwrap();
    let id = iphone().expect("no iPhone").id;
    let (session, access) = Session::open_fully(&id).unwrap();
    (com, session, access)
}

#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_is_listed_by_month() {
    let (_com, mut session, access) = opened();
    println!("open for writing: {}", access == Access::Write);
    println!("operations of its maker: {:04X?}", session.operations());
    match session.request(0x1001, &[]) {
        Ok(answer) => println!("operations: {:04X?}", operations_of(&answer)),
        Err(error) => println!("operations: {error}"),
    }
    let never = AtomicBool::new(false);
    let storage = session.list(&[], &never).unwrap().remove(0);
    println!("takes {:?}", session.takes(&storage));
    for round in 0..2 {
        let started = Instant::now();
        let all = media(&mut session);
        let mut kinds = std::collections::BTreeMap::<String, (usize, u64)>::new();
        for (_, item) in &all {
            let kind = kinds.entry(extension(&item.name)).or_default();
            *kind = (kind.0 + 1, kind.1.max(item.size));
        }
        let dated = all.iter().filter(|(_, item)| item.modified.is_some());
        println!(
            "round {round}: {} files, {} dated, in {:?}: {kinds:?}",
            all.len(),
            dated.count(),
            started.elapsed()
        );
    }
}

/// From the answer to `GetDeviceInfo`.
fn operations_of(answer: &[u8]) -> Vec<u16> {
    let word = |at: usize| u16::from_le_bytes([answer[at], answer[at + 1]]);
    let at = 8 + 1 + 2 * answer[8] as usize + 2;
    let count = usize::from(word(at));
    (0..count).map(|one| word(at + 4 + 2 * one)).collect()
}

/// What the grid, the hover and the Viewer ask for.
#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_gives_its_thumbnails() {
    let (_com, mut session, _) = opened();
    let mut seen = HashMap::<String, usize>::new();
    for (_, item) in media(&mut session) {
        let known = seen.entry(extension(&item.name)).or_default();
        *known += 1;
        if *known > 5 || item.size > 40 << 20 {
            continue;
        }
        let read = |resource| {
            let (started, mut bytes) = (Instant::now(), Vec::new());
            let read = session.stream(&item, resource, &mut |piece| {
                bytes.extend_from_slice(piece);
                Ok(())
            });
            let shown = read.map(|()| (bytes.len(), device_tests::jpeg(&bytes)));
            format!("{shown:?} in {:?}", started.elapsed())
        };
        println!("{} of {} bytes", extension(&item.name), item.size);
        println!("  thumbnail {}", read(&WPD_RESOURCE_THUMBNAIL));
        println!("  whole {}", read(&WPD_RESOURCE_DEFAULT));
    }
}

/// The standard request for a part, whose offset stops at 4 GiB.
const STANDARD_PART: u32 = 0x101B;

#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_gives_the_parts_of_a_file() {
    let (_com, mut session, _) = opened();
    let mut all: Vec<Item> = media(&mut session)
        .into_iter()
        .map(|(_, item)| item)
        .collect();
    all.sort_by_key(|item| item.size);
    let small = all[all.len() / 10].clone();
    let part = |item: &Item, offset: u64, length: u32| {
        let handle = mtp::handle(&item.id).unwrap();
        session.request(STANDARD_PART, &[handle, offset as u32, length])
    };
    println!(
        "first part: {:?}",
        part(&small, 0, 1000).map(|part| part.len())
    );
    let largest = all.last().unwrap().clone();
    let compared = all.iter().filter(|item| item.size < 60 << 20);
    let step = (compared.clone().count() / 12).max(1);
    for item in compared.rev().step_by(step).chain([&largest]) {
        let (started, mut hash, mut size) = (Instant::now(), blake3::Hasher::new(), 0);
        let (mut first, mut slowest) = (None, Duration::ZERO);
        while size < item.size {
            let asked = Instant::now();
            let part = match part(item, size, PART) {
                Ok(part) if !part.is_empty() => part,
                other => {
                    println!("  stopped at {size}: {:?}", other.map(|part| part.len()));
                    break;
                }
            };
            first.get_or_insert(asked.elapsed());
            slowest = slowest.max(asked.elapsed());
            hash.update(&part);
            size += part.len() as u64;
        }
        let parts = started.elapsed();
        let (started, mut whole) = (Instant::now(), (blake3::Hasher::new(), 0));
        if item.size < 60 << 20 {
            let read = session.stream(item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
                whole.0.update(piece);
                whole.1 += piece.len() as u64;
                Ok(())
            });
            println!("  whole: {read:?} in {:?}", started.elapsed());
        }
        println!(
            "{} of {} bytes: {size} by parts in {parts:?}, first {first:?}, slowest {slowest:?}, \
             whole {} bytes, same: {}",
            extension(&item.name),
            item.size,
            whole.1,
            whole.0.finalize() == hash.finalize()
        );
    }
}

/// Stopping the copy of a video cancels its transfer, which mutes a Pixel after a few times.
#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_still_answers_after_cancelled_readings() {
    let (_com, mut session, _) = opened();
    let mut all: Vec<Item> = media(&mut session)
        .into_iter()
        .map(|(_, item)| item)
        .collect();
    all.sort_by_key(|item| item.size);
    let small = &all[all.len() / 2];
    let whole = |item: &Item| {
        let mut size = 0;
        let read = session.stream(item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
            size += piece.len() as u64;
            Ok(())
        });
        read.map(|()| size)
    };
    assert_eq!(whole(small).unwrap(), small.size);
    let large: Vec<&Item> = all.iter().filter(|item| item.size > 30 << 20).collect();
    println!("{} large videos", large.len());
    let rounds = std::env::var("ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok());
    for round in 0..rounds.unwrap_or(3) {
        let item = large[large.len() - 1 - round % large.len()];
        let (started, mut size) = (Instant::now(), 0);
        let stop = (round as u64 * 7 % 20) << 20;
        let mut asked = None;
        let read = session.stream(item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
            size += piece.len() as u64;
            if size > stop {
                asked = Some(Instant::now());
                return Err(session::cancelled());
            }
            Ok(())
        });
        let stopped = asked.map(|asked| asked.elapsed());
        let next = Instant::now();
        let answer = whole(small);
        println!(
            "{round}: {} of {} bytes in {:?}, {read:?}, stopped in {stopped:?}, next file {answer:?} in {:?}",
            size, item.size, started.elapsed(), next.elapsed()
        );
        assert_eq!(answer.unwrap(), small.size);
    }
}

/// Kept waiting for five seconds, an iPhone gives each file the content of another until it is
/// plugged in again: see `patience`.
#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_read_slowly_still_gives_what_is_asked() {
    let (_com, mut session, _) = opened();
    let mut all: Vec<Item> = media(&mut session)
        .into_iter()
        .map(|(_, item)| item)
        .collect();
    all.sort_by_key(|item| item.size);
    // Six seconds are enough to read the rest of the first, not of the second.
    let first = |size: u64| all.iter().find(|item| item.size > size).unwrap();
    let kept = [
        (2000, first(60 << 20)),
        (6000, first(60 << 20)),
        (6000, first(400 << 20)),
    ];
    let others = all
        .iter()
        .filter(|item| (300 << 10..8 << 20).contains(&item.size));
    let others: Vec<&Item> = others.step_by(20).take(8).collect();
    for (time, large) in kept {
        let mut size = 0;
        let read = session.stream(large, &WPD_RESOURCE_DEFAULT, &mut |piece| {
            if (20 << 20..21 << 20).contains(&size) {
                std::thread::sleep(Duration::from_millis(time));
            }
            size += piece.len() as u64;
            Ok(())
        });
        println!("kept {time} ms: {size} of {} bytes, {read:?}", large.size);
        assert!(session.in_step());
        for item in &others {
            let mut size = 0;
            let read = session.stream(item, &WPD_RESOURCE_DEFAULT, &mut |piece| {
                size += piece.len() as u64;
                Ok(())
            });
            assert!(read.is_ok() && size == item.size, "{read:?}");
        }
        let lost = read.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock);
        assert_eq!(lost, time > 3000);
    }
}

/// Best on an iPhone just plugged in, whose folders the driver has not read yet.
#[test]
#[ignore = "needs an iPhone plugged in, showing its photos"]
fn an_iphone_serves_the_interface_during_a_transfer() {
    let (_com, mut session, _) = opened();
    let never = AtomicBool::new(false);
    let storage = session.list(&[], &never).unwrap().remove(0).name;
    let mut months = session
        .list(std::slice::from_ref(&storage), &never)
        .unwrap();
    months.sort_by(|left, right| right.name.cmp(&left.name));
    let mut months = months.into_iter().map(|month| {
        let root = portable_path::root(&iphone().unwrap().name);
        let folder = [storage.clone(), month.name];
        (
            portable_path::folder(&root["mtp://".len()..], &folder),
            folder,
        )
    });
    // The copy of a video, by an operation.
    let large = months.by_ref().find_map(|(path, folder)| {
        let items = session.list(&folder, &never).unwrap().into_iter();
        let mut large = items.filter(|item| (100 << 20..700 << 20).contains(&item.size));
        Some(portable_path::child(&path, &large.next_back()?.name))
    });
    let large = large.expect("no video of 100 to 700 MiB");
    let others: Vec<String> = months.map(|(path, _)| path).take(4).collect();
    println!("{} folders left", others.len());
    let (sender, started) = channel();
    let interface = std::thread::spawn(move || {
        started.recv().unwrap();
        for folder in others {
            let clock = Instant::now();
            let files = list(&folder, Default::default()).map(|files| files.len());
            println!("  {files:?} listed in {:?}", clock.elapsed());
            let Some(photo) = list(&folder, Default::default())
                .ok()
                .and_then(|files| files.into_iter().find(|file| file.size < 1 << 20))
            else {
                continue;
            };
            let (clock, mut size) = (Instant::now(), 0);
            let whole = PortableContent::Whole;
            let read = read(
                &photo.path,
                whole,
                1 << 20,
                Default::default(),
                &mut |piece| {
                    size += piece.len();
                    Ok(())
                },
            );
            println!("  photo {read:?}, {size} bytes in {:?}", clock.elapsed());
        }
    });
    let mut operation = open(&large).unwrap();
    for round in 0..2 {
        let (clock, mut size) = (Instant::now(), 0);
        let read = operation.read(&large, &mut |piece| {
            size += piece.len() as u64;
            if size > 5 << 20 {
                let _ = sender.send(());
            }
            Ok(())
        });
        println!(
            "  round {round}: {size} bytes {read:?} in {:?}",
            clock.elapsed()
        );
    }
    interface.join().unwrap();
}
