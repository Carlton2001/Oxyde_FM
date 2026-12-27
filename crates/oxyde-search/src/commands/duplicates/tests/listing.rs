use super::*;
use crate::commands::duplicates::{Shown, EVERYTHING};
use crate::models::file_entry::file_entry_from_metadata;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

const ALL: Scope = Scope {
    shown: EVERYTHING,
    managed: None,
};

fn several(root: &Path) -> Disks {
    Disks::with(root, |_| 1 << 43, |_| true)
}

fn one(root: &Path) -> Disks {
    Disks::with(root, |_| 0, |_| false)
}

fn write(root: &Path, file: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, file).unwrap();
}

/// The files listed, by their path from `root`, with `/` everywhere.
fn listed(root: &Path, disks: &Disks, scope: Scope) -> BTreeSet<String> {
    let running = AtomicBool::new(false);
    let count = AtomicUsize::new(0);
    let files = list_files(root, disks, &Turns::new(), scope, &running, &|| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(count.into_inner(), files.len());
    let paths: BTreeSet<_> = files
        .iter()
        .map(|file| {
            let path = file.path();
            assert_eq!(path.file_name(), Some(file.name()));
            assert_eq!(file.size(), std::fs::metadata(&path).unwrap().len());
            let path = path.strip_prefix(root).unwrap();
            path.to_string_lossy().replace('\\', "/")
        })
        .collect();
    assert_eq!(paths.len(), files.len(), "a file is listed once");
    paths
}

#[test]
fn threads_list_the_files_of_a_single_one() {
    let root = tempfile::tempdir().unwrap();
    let mut expected = BTreeSet::new();
    for folder in 0..40 {
        // Files before, inside and after the folders around them.
        for file in ["1", "a/1", "a/b/1", "a/z", "m/1", "z"] {
            let file = format!("{folder:02}/{file}");
            write(root.path(), &file);
            expected.insert(file);
        }
        std::fs::create_dir(root.path().join(format!("{folder:02}/empty"))).unwrap();
    }
    for disks in [one, several] {
        assert_eq!(listed(root.path(), &disks(root.path()), ALL), expected);
    }
}

#[test]
fn every_thread_follows_the_scope() {
    let root = tempfile::tempdir().unwrap();
    for file in [
        "a",
        "folder/a",
        "folder/$Recycle.Bin/S-1/deleted",
        ".Trash-1000/files/deleted",
        "Applications/inside/a",
        "concealed/inside/a",
        "folder/concealed",
    ] {
        write(root.path(), file);
    }
    #[cfg(windows)]
    for hidden in ["concealed", "folder/concealed"] {
        let hidden = root.path().join(hidden);
        let attrib = std::process::Command::new("attrib")
            .arg("+h")
            .arg(hidden)
            .status();
        assert!(attrib.unwrap().success());
    }
    #[cfg(not(windows))]
    for folder in ["", "folder"] {
        std::fs::write(root.path().join(folder).join(".hidden"), "concealed\n").unwrap();
    }
    let scope = |hidden| Scope {
        shown: Shown {
            hidden,
            system: true,
        },
        managed: Some(|folder| folder.ends_with("Applications")),
    };
    for disks in [one, several] {
        let disks = disks(root.path());
        let shown = listed(root.path(), &disks, scope(false));
        assert_eq!(shown.iter().collect::<Vec<_>>(), ["a", "folder/a"]);
        let mut all = listed(root.path(), &disks, scope(true));
        all.retain(|file| !file.ends_with(".hidden"));
        assert_eq!(
            all.iter().collect::<Vec<_>>(),
            ["a", "concealed/inside/a", "folder/a", "folder/concealed"]
        );
    }
}

#[test]
fn links_are_neither_listed_nor_entered() {
    let (root, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(target.path(), "inside");
    write(root.path(), "folder/file");
    let link = root.path().join("folder").join("link");
    #[cfg(windows)]
    {
        // A junction, as a volume mounted in a folder: no privilege is needed.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(target.path())
            .output()
            .unwrap();
        assert!(made.status.success());
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target.path(), &link).unwrap();
        let inside = target.path().join("inside");
        std::os::unix::fs::symlink(inside, root.path().join("folder/file link")).unwrap();
    }
    assert!(link.join("inside").exists());
    for disks in [one, several] {
        let files = listed(root.path(), &disks(root.path()), ALL);
        assert_eq!(files.iter().collect::<Vec<_>>(), ["folder/file"]);
    }
}

#[test]
fn a_disk_is_identified_once_however_many_files_it_holds() {
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    let root = tempfile::tempdir().unwrap();
    for folder in 0..20 {
        write(root.path(), &format!("{folder}/a/file"));
        write(root.path(), &format!("{folder}/file"));
    }
    let running = AtomicBool::new(false);
    let ssd = |_: &Path| {
        ASKED.fetch_add(1, Ordering::Relaxed);
        false
    };
    for (disks, asked) in [(one(root.path()), 1), (several(root.path()), 2)] {
        let turns = Turns::with(ssd, |_| 7);
        let files = list_files(root.path(), &disks, &turns, ALL, &running, &|| {});
        assert_eq!(files.len(), 40);
        assert_eq!(ASKED.load(Ordering::Relaxed), asked);
    }
}

#[test]
fn a_cancelled_walk_lists_nothing_more() {
    let root = tempfile::tempdir().unwrap();
    for file in 0..60 {
        write(root.path(), &format!("{}/{}/{file}", file % 5, file % 15));
    }
    for after in 0..60 {
        // Each other thread may have been keeping a file.
        for (disks, more) in [
            (one(root.path()), 0),
            (several(root.path()), MAX_READERS - 1),
        ] {
            let cancel = AtomicBool::new(after == 0);
            // Locked until cancelled: a thread paused in between would let the others go on.
            let found = Mutex::new(0);
            let count = || {
                let mut found = found.lock().unwrap();
                *found += 1;
                if *found == after {
                    cancel.store(true, Ordering::Relaxed);
                }
            };
            let files = list_files(root.path(), &disks, &Turns::new(), ALL, &cancel, &count);
            assert_eq!(files.len(), found.into_inner().unwrap());
            assert!(files.len() >= after && files.len() <= after + more);
        }
    }
}

#[test]
#[should_panic(expected = "a broken count")]
fn a_panic_in_a_thread_ends_the_walk() {
    let root = tempfile::tempdir().unwrap();
    for file in 0..60 {
        write(root.path(), &format!("{file}/{file}"));
    }
    let here = thread::current().id();
    let running = AtomicBool::new(false);
    let disks = several(root.path());
    let broken = AtomicBool::new(false);
    list_files(root.path(), &disks, &Turns::new(), ALL, &running, &|| {
        if thread::current().id() != here {
            broken.store(true, Ordering::Relaxed);
            panic!("a broken count");
        }
        // Leaves the folders to the threads.
        thread::sleep(Duration::from_millis(1));
    });
    assert!(!broken.into_inner(), "the walk hid the panic of a thread");
    // One processor: nothing was read by another thread.
    panic!("a broken count");
}

/// The threads that kept files of a walk.
fn readers(root: &Path, disks: &Disks, scope: Scope) -> usize {
    let readers = Mutex::new(HashSet::new());
    let running = AtomicBool::new(false);
    let files = list_files(root, disks, &Turns::new(), scope, &running, &|| {
        // Long enough for every thread to come and take a folder.
        thread::sleep(Duration::from_micros(500));
        readers.lock().unwrap().insert(thread::current().id());
    });
    assert!(files.len() >= 40);
    readers.into_inner().unwrap().len()
}

#[test]
fn threads_share_the_folders_of_an_internal_disk_only() {
    let root = tempfile::tempdir().unwrap();
    for file in 0..40 {
        write(root.path(), &format!("{file}/inner/{file}"));
    }
    assert_eq!(readers(root.path(), &one(root.path()), ALL), 1);
    if thread::available_parallelism().is_ok_and(|threads| threads.get() > 1) {
        assert!(readers(root.path(), &several(root.path()), ALL) > 1);
    }
}

/// `/dev` holds folders of other devices on every Linux system.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_mounted_under_the_searched_folder_follows_its_own_rule() {
    let root = Path::new("/dev");
    let folder = tempfile::tempdir_in("/dev/shm").unwrap();
    for file in 0..40 {
        write(folder.path(), &format!("{file}/inner/{file}"));
    }
    let scope = Scope {
        shown: EVERYTHING,
        managed: Some(|folder| {
            folder.parent() == Some(Path::new("/dev")) && !folder.ends_with("shm")
        }),
    };
    let mounted = Disks::with(root, |_| 1 << 43, |path| !path.starts_with("/dev/shm"));
    assert_eq!(readers(root, &mounted, scope), 1);
    if thread::available_parallelism().is_ok_and(|threads| threads.get() > 1) {
        assert!(readers(root, &several(root), scope) > 1);
    }
}

#[test]
fn a_root_gone_meanwhile_lists_nothing() {
    let root = tempfile::tempdir().unwrap();
    let absent = root.path().join("absent");
    for disks in [one, several] {
        assert!(listed(&absent, &disks(&absent), ALL).is_empty());
    }
}

#[test]
fn a_listed_file_is_described_as_its_own_metadata_do() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "folder/file.txt");
    write(root.path(), "folder/concealed.txt");
    write(root.path(), ".dotted");
    #[cfg(windows)]
    {
        let concealed = root.path().join("folder/concealed.txt");
        let attrib = std::process::Command::new("attrib")
            .args(["+h", "+s"])
            .arg(concealed)
            .status();
        assert!(attrib.unwrap().success());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o640);
        std::fs::set_permissions(root.path().join("folder/file.txt"), mode).unwrap();
    }
    let running = AtomicBool::new(false);
    for disks in [one, several] {
        let disks = disks(root.path());
        let files = list_files(root.path(), &disks, &Turns::new(), ALL, &running, &|| {});
        assert_eq!(files.len(), 3);
        for file in &files {
            let path = file.path();
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            assert_eq!(
                format!("{:?}", file.entry().unwrap()),
                format!("{:?}", file_entry_from_metadata(&path, &metadata))
            );
        }
    }
}
