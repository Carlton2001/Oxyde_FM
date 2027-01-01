//! The guards of one folder serve all its entries only while nothing can redirect them.
use super::*;
use crate::platform::windows_reparse_tests::{junction, Retarget};
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    DefineDosDeviceW, GetLogicalDrives, DDD_EXACT_MATCH_ON_REMOVE, DDD_NO_BROADCAST_SYSTEM,
    DDD_RAW_TARGET_PATH, DDD_REMOVE_DEFINITION, DEFINE_DOS_DEVICE_FLAGS,
};

/// A folder holding `a` and `b`, whose content tells it from another one.
fn folder(path: &Path, content: &str) -> PathBuf {
    fs::create_dir_all(path).unwrap();
    for name in ["a", "b"] {
        fs::write(path.join(name), content).unwrap();
    }
    path.to_owned()
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn changes(folder: &Path) -> Vec<Change> {
    let sources = ["a", "b"].map(|name| Source::capture(folder.join(name)).unwrap());
    let changes = prepare(&[(0, &sources[0], "x"), (1, &sources[1], "y")]).unwrap();
    assert_eq!(changes.len(), 2);
    changes
}

/// The object behind the guards, to tell kept ones from new ones.
fn held(folder: &mut SharedParents, path: &Path) -> *const crate::systems::kept_handles::KeptFile {
    Arc::as_ptr(&folder.of(path).unwrap().shared_directory())
}

/// A drive letter of this session, removed with the value; nothing is told of it.
struct Drive {
    letter: String,
    target: Vec<u16>,
}

impl Drive {
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn define(&self, flags: DEFINE_DOS_DEVICE_FLAGS) -> windows::core::Result<()> {
        let letter = Self::wide(&self.letter);
        let flags = flags | DDD_NO_BROADCAST_SYSTEM | DDD_RAW_TARGET_PATH;
        unsafe { DefineDosDeviceW(flags, PCWSTR(letter.as_ptr()), PCWSTR(self.target.as_ptr())) }
    }

    fn new(letter: &str, target: &Path) -> Self {
        let drive = Self {
            letter: letter.to_owned(),
            target: r"\??\"
                .encode_utf16()
                .chain(target.as_os_str().encode_wide())
                .chain(Some(0))
                .collect(),
        };
        drive.define(DEFINE_DOS_DEVICE_FLAGS(0)).unwrap();
        drive
    }

    fn free_letter() -> String {
        let used = unsafe { GetLogicalDrives() };
        let free = (b'D'..=b'Z').rev().find(|c| used & (1 << (c - b'A')) == 0);
        format!("{}:", char::from(free.expect("no free drive letter")))
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        let _ = self.define(DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE);
    }
}

#[test]
fn one_folder_is_held_once_and_no_parent_moves_meanwhile() {
    let root = tempfile::tempdir().unwrap();
    let above = root.path().join("above");
    let first = folder(&above.join("first"), "first");
    let second = folder(&root.path().join("second"), "second");
    let mut guards = SharedParents::default();
    let kept = held(&mut guards, &first.join("a"));
    assert_eq!(held(&mut guards, &first.join("b")), kept);
    for (from, to) in [
        (&first, above.join("away")),
        (&above, root.path().join("away")),
    ] {
        assert!(fs::rename(from, to).is_err());
    }
    // Another folder releases the first one, which its own rename needs.
    guards.of(&second.join("a")).unwrap();
    fs::rename(&first, above.join("away")).unwrap();
    assert!(fs::rename(&second, root.path().join("moved")).is_err());
    guards.of(&second).unwrap();
    fs::rename(&second, root.path().join("moved")).unwrap();
}

#[test]
fn each_entry_is_still_checked_under_shared_guards() {
    let root = tempfile::tempdir().unwrap();
    let selected = folder(&root.path().join("selected"), "old");
    let changes = changes(&selected);
    let mut guards = SharedParents::default();
    changes[0].apply(&mut guards, true).unwrap();
    // The names in a held folder stay free: the entry itself is replaced.
    fs::rename(selected.join("b"), root.path().join("b")).unwrap();
    fs::write(selected.join("b"), "another").unwrap();
    let error = changes[1].apply(&mut guards, true).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    changes[0].apply(&mut guards, false).unwrap();
    assert_eq!(names(&selected), ["a", "b"]);
    assert_eq!(fs::read(selected.join("b")).unwrap(), b"another");
}

#[test]
fn a_folder_and_its_files_are_renamed_restored_and_undone() {
    let root = tempfile::tempdir().unwrap();
    let selected = folder(&root.path().join("selected"), "old");
    let batch = || {
        let mut changes = changes(&selected);
        let parent = Source::capture(selected.clone()).unwrap();
        changes.extend(prepare(&[(2, &parent, "renamed")]).unwrap());
        changes
    };
    let progress = Progress::default();
    let changes = batch();
    execute(changes.clone(), &HistoryManager::new(), &progress).unwrap();
    assert_eq!(names(&root.path().join("renamed")), ["x", "y"]);
    replay(&changes, false).unwrap();
    assert_eq!(names(&selected), ["a", "b"]);
    // The last row fails: the files come back under the guards of their folder.
    let changes = batch();
    fs::create_dir(root.path().join("renamed")).unwrap();
    let failure = execute(changes, &HistoryManager::new(), &progress).unwrap_err();
    assert_eq!((failure.restored, failure.left.len()), (2, 0));
    assert_eq!(names(&selected), ["a", "b"]);
}

#[test]
fn a_junction_is_held_again_for_each_entry_and_cannot_be_retargeted_between_them() {
    let root = tempfile::tempdir().unwrap();
    let selected = folder(&root.path().join("selected"), "selected");
    let outside = folder(&root.path().join("outside"), "outside witness");
    let (link, template) = (root.path().join("link"), root.path().join("template"));
    junction(&link, &selected);
    junction(&template, &outside);
    let changes = changes(&link);
    let mut guards = SharedParents::default();
    changes[0].apply(&mut guards, true).unwrap();
    assert!(!guards.of(&link.join("b")).unwrap().names_are_fixed());
    let retarget = Retarget::new(&link, &template);
    retarget.apply();
    let error = changes[1].apply(&mut guards, true).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(names(&outside), ["a", "b"]);
    assert_eq!(names(&selected), ["b", "x"]);
    drop((guards, retarget));
    fs::remove_dir(link).unwrap();
    fs::remove_dir(template).unwrap();
}

#[test]
fn a_substituted_drive_is_never_shared_and_a_changed_letter_is_noticed() {
    let root = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(root.path()).unwrap();
    let plain = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    let volume = plain.ancestors().last().unwrap().to_owned();
    let below = plain.strip_prefix(&volume).unwrap();
    folder(&plain.join("selected"), "selected");
    // The same path under another root, where the letter will lead.
    let decoy = plain.join("decoy");
    let witness = folder(&decoy.join(below).join("selected"), "outside witness");
    let letter = Drive::free_letter();
    let drive_root = PathBuf::from(format!("{letter}\\"));

    let drive = Drive::new(&letter, &plain);
    let mut guards = SharedParents::default();
    let shown = drive_root.join("selected").join("a");
    assert!(!guards.of(&shown).unwrap().names_are_fixed());
    drop((guards, drive));

    // A letter for the whole volume names the same folders as the volume's own.
    let drive = Drive::new(&letter, &volume);
    let selected = drive_root.join(below).join("selected");
    let changes = changes(&selected);
    let mut guards = SharedParents::default();
    changes[0].apply(&mut guards, true).unwrap();
    assert!(guards.of(&selected.join("b")).unwrap().names_are_fixed());
    drop(drive);
    let drive = Drive::new(&letter, &decoy);
    let error = changes[1].apply(&mut guards, true).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(names(&witness), ["a", "b"]);
    assert_eq!(names(&plain.join("selected")), ["b", "x"]);
    drop((guards, drive));
    assert!(!drive_root.exists());
}

#[test]
fn a_reading_keeps_the_guards_of_a_linked_folder_until_the_link_leads_elsewhere() {
    let root = tempfile::tempdir().unwrap();
    let selected = folder(&root.path().join("selected"), "selected");
    let outside = folder(&root.path().join("outside"), "outside");
    let (link, template) = (root.path().join("link"), root.path().join("template"));
    junction(&link, &selected);
    junction(&template, &outside);
    let mut guards = SharedParents::reading();
    let kept = held(&mut guards, &link.join("a"));
    assert_eq!(held(&mut guards, &link.join("b")), kept);
    let retarget = Retarget::new(&link, &template);
    retarget.apply();
    let parents = guards.of(&link.join("b")).unwrap();
    assert_eq!(
        parents.resolved_directory(),
        fs::canonicalize(&outside).unwrap()
    );
    drop((guards, retarget));
    fs::remove_dir(link).unwrap();
    fs::remove_dir(template).unwrap();
}
