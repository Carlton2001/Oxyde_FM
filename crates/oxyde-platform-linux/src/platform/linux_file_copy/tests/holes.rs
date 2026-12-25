//! Files with holes, as disk images: across volumes and, where blocks are not shared, on one.
use super::*;
use std::path::PathBuf;

const MIB: u64 = 1024 * 1024;

/// `size` bytes holding only `parts`, each given by its offset and its length.
fn sparse(path: &Path, size: u64, parts: &[(u64, usize)]) {
    let file = File::create(path).unwrap();
    file.set_len(size).unwrap();
    for (offset, length) in parts {
        let bytes: Vec<u8> = (0..*length).map(|at| (at % 251) as u8 + 1).collect();
        file.write_all_at(&bytes, *offset).unwrap();
    }
}

fn allocated(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().blocks() * 512
}

/// Copies, checking what is reported on the way. Returns the last progress.
fn copy_reported(source: &Path, destination: &Path, during: &mut dyn FnMut(u64)) -> u64 {
    let parent = File::open(destination.parent().unwrap()).unwrap();
    let (mut reached, mut readable) = (0, 0);
    copy(
        source,
        destination,
        None,
        &parent,
        &mut |_| Ok(()),
        &mut |output, bytes, _| {
            assert!(bytes >= readable);
            readable = bytes;
            // Holes included: a verification may be reading behind the copy.
            output.read_exact_at(&mut [0], bytes - 1).unwrap();
        },
        &mut |bytes| {
            assert!(bytes >= reached, "{bytes} after {reached}");
            reached = bytes;
            during(bytes);
            Ok(())
        },
    )
    .unwrap();
    reached
}

/// Folders to copy from and to: on one volume, then on two where the computer has them.
struct Folders {
    pairs: Vec<(PathBuf, PathBuf)>,
    _held: Vec<tempfile::TempDir>,
}

fn folders() -> Folders {
    let root = tempfile::tempdir().unwrap();
    let one = root.path().to_path_buf();
    let mut folders = Folders {
        pairs: vec![(one.clone(), one.clone())],
        _held: vec![root],
    };
    if let Ok(memory) = tempfile::tempdir_in("/dev/shm") {
        let other = memory.path().to_path_buf();
        folders.pairs.push((one.clone(), other.clone()));
        folders.pairs.push((other, one));
        folders._held.push(memory);
    }
    folders
}

#[test]
fn holes_stay_holes_wherever_they_are() {
    // Before, between and after the data, some of it not aligned on a block.
    let layouts: [(u64, &[(u64, usize)]); 4] = [
        (64 * MIB, &[(MIB, 300_000), (40 * MIB + 77, 5_000)]),
        (32 * MIB + 5, &[(0, 10_000)]),
        (32 * MIB + 5, &[(32 * MIB, 5)]),
        (32 * MIB, &[]),
    ];
    for (size, parts) in layouts {
        for (from, to) in &folders().pairs {
            let source = from.join("source");
            let destination = to.join("copy");
            sparse(&source, size, parts);
            assert_eq!(copy_reported(&source, &destination, &mut |_| {}), size);
            assert!(
                std::fs::read(&source).unwrap() == std::fs::read(&destination).unwrap(),
                "{parts:?}"
            );
            assert!(
                allocated(&destination) <= 2 * MIB,
                "{} for {parts:?}",
                allocated(&destination)
            );
            std::fs::remove_file(destination).unwrap();
        }
    }
}

#[test]
fn a_file_without_holes_is_not_given_any() {
    for (from, to) in &folders().pairs {
        let source = from.join("source");
        // Zeros written by a program are data, as for any copy.
        std::fs::write(&source, vec![0; 3 * MIB as usize]).unwrap();
        File::open(&source).unwrap().sync_all().unwrap();
        let destination = to.join("copy");
        copy_reported(&source, &destination, &mut |_| {});
        assert_eq!(std::fs::metadata(&destination).unwrap().len(), 3 * MIB);
        assert!(allocated(&destination) >= 3 * MIB);
        std::fs::remove_file(destination).unwrap();
    }
}

#[test]
fn a_source_cut_or_extended_during_its_copy_gives_one_of_its_states() {
    for (from, to) in &folders().pairs {
        for length in [20 * MIB, 90 * MIB] {
            let source = from.join("source");
            let destination = to.join("copy");
            sparse(&source, 64 * MIB, &[(0, 300_000), (50 * MIB, 300_000)]);
            let changed = File::options().write(true).open(&source).unwrap();
            let mut once = false;
            copy_reported(&source, &destination, &mut |bytes| {
                if bytes > 0 && !std::mem::replace(&mut once, true) {
                    changed.set_len(length).unwrap();
                }
            });
            let copied = std::fs::read(&destination).unwrap();
            // Shared blocks were taken at once, before the change.
            assert!([length, 64 * MIB].contains(&(copied.len() as u64)));
            let now = std::fs::read(&source).unwrap();
            let common = copied.len().min(now.len());
            assert!(copied[..common] == now[..common]);
            std::fs::remove_file(destination).unwrap();
        }
    }
}
