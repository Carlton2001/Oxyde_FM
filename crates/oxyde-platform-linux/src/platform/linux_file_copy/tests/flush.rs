//! A few files are flushed by themselves, with their folders, where the volume allows it.
//! Run with `TMPDIR` on ext4, XFS or Btrfs: elsewhere the volume is flushed whole.
use super::*;
use crate::systems::copy_durability::Pending;
use rustix::fs::{Mode, OFlags};

fn written(folder: &Path, name: &str) -> File {
    std::fs::write(folder.join(name), name).unwrap();
    File::open(folder.join(name)).unwrap()
}

/// The folders asked for while `items` files are flushed.
fn folders_asked(items: usize, folder: &File, path: &Path) -> usize {
    let pending = Pending::for_items(items);
    for index in 0..items {
        pending
            .record(&written(path, &format!("{items}-{index}")))
            .unwrap();
    }
    let mut asked = 0;
    pending
        .flush_in(|flush| {
            asked += 1;
            flush(folder)
        })
        .unwrap();
    // Forgotten: a second flush has nothing left.
    pending
        .flush_in(|_| panic!("nothing was recorded since"))
        .unwrap();
    asked
}

#[test]
fn a_few_files_are_flushed_with_their_folder_and_many_with_their_volume() {
    let root = tempfile::tempdir().unwrap();
    let folder = File::open(root.path()).unwrap();
    let alone = usize::from(flushes_alone(&folder));
    assert_eq!(folders_asked(1, &folder, root.path()), alone);
    assert_eq!(folders_asked(Pending::FEW, &folder, root.path()), alone);
    assert_eq!(folders_asked(Pending::FEW + 1, &folder, root.path()), 0);
}

#[test]
fn a_folder_that_cannot_be_flushed_leaves_it_to_the_volume() {
    let root = tempfile::tempdir().unwrap();
    let located = File::from(
        rustix::fs::open(
            root.path(),
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .unwrap(),
    );
    assert!(!flushes_alone(&located));
    assert!(located.sync_all().is_err());
    folders_asked(2, &located, root.path());
}

#[test]
fn a_volume_without_a_log_is_flushed_whole() {
    let Ok(root) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    assert!(!flushes_alone(&written(root.path(), "file")));
}
