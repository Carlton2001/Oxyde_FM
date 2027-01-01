use super::{recover_in, write_file, write_folder, write_private, Entry};
use crate::platform::platform;
use crate::systems::path_parents::HeldParents;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A folder for one test. The emptied notes its thread keeps go first: open, they would keep it.
struct Root(tempfile::TempDir);

impl Root {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        super::SPARES.with(|spares| spares.borrow_mut().clear());
    }
}

/// Notes that still name something: an emptied note waits for the thread's next file.
fn noted(notes: &Path) -> usize {
    std::fs::read_dir(notes)
        .unwrap()
        .filter(|note| note.as_ref().unwrap().metadata().unwrap().len() > 0)
        .count()
}

/// A partial file and its note, as a copy leaves them.
fn partial(root: &Path, notes: &Path, name: &str) -> (PathBuf, Entry) {
    let path = root.join(name);
    let parents = HeldParents::new(&path).unwrap();
    let mut output = platform()
        .create_operation_output(parents.directory(), &path)
        .unwrap();
    output.write_all(b"partial copy").unwrap();
    let identity = platform().file_identity(&output).unwrap();
    let created = output.metadata().unwrap().created().ok();
    let entry = write_file(notes, &path, identity, created).unwrap();
    (path, entry)
}

/// A staging folder with a partial output and its note, as earlier versions left them.
fn stage(root: &Path, notes: &Path, name: &str) -> (PathBuf, Entry) {
    let parents = HeldParents::new(&root.join("destination")).unwrap();
    let path = root.join(name);
    let (directory, pin) = platform()
        .create_copy_staging(parents.directory(), &path)
        .unwrap();
    let mut output = platform()
        .create_operation_output(&directory, &path.join("output"))
        .unwrap();
    output.write_all(b"partial copy").unwrap();
    let entry = write_folder(notes, &path, &directory, &pin).unwrap();
    (path, entry)
}

/// The process ends: its lock goes, its note stays. A process another test forks meanwhile
/// shares the lock until it executes, so the note counts as ended once it can be locked.
fn end(mut entry: Entry) {
    drop(entry.lock.take());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while platform().lock_cache_file(&entry.path).is_err() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::mem::forget(entry);
}

#[test]
fn a_file_whose_note_was_settled_stays_after_the_next_start() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, mut entry) = partial(root.path(), &notes, "moved.jpg");
    entry.settle().unwrap();
    end(entry);
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert_eq!(std::fs::read(path).unwrap(), b"partial copy");
    assert_eq!(std::fs::read_dir(&notes).unwrap().count(), 0);
}

#[test]
fn an_ended_process_leaves_nothing_after_the_next_start() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = stage(root.path(), &notes, ".oxyde-copy-ended");
    end(entry);
    let recovered = recover_in(&notes);
    assert_eq!(recovered.removed, std::slice::from_ref(&path));
    assert!(recovered.kept.is_empty());
    assert!(!path.exists());
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_name_that_is_no_text_is_noted_too() {
    #[cfg(unix)]
    let name: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![b'a', 0xe9]);
    #[cfg(windows)]
    let name: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xd800]);
    let root = Root::new();
    let folder = root.path().join(name);
    std::fs::create_dir(&folder).unwrap();
    let notes = root.path().join("notes");
    let (path, entry) = partial(&folder, &notes, "partial");
    end(entry);
    assert_eq!(recover_in(&notes).removed, [path]);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

/// Such as what an archive gave on its way to a protected folder.
#[test]
fn a_private_folder_goes_whole_without_a_word() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let private = root.path().join("oxyde-extract-ended");
    std::fs::create_dir_all(private.join("album/below")).unwrap();
    std::fs::write(private.join("album/below/file"), "decoded").unwrap();
    let running = write_private(&notes, &private).unwrap();
    recover_in(&notes);
    assert!(private.exists());
    end(running);
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert!(!private.exists());
    assert_eq!(noted(&notes), 0);

    // Another one that has its name stays.
    std::fs::create_dir(&private).unwrap();
    end(write_private(&notes, &private).unwrap());
    std::fs::rename(&private, root.path().join("first")).unwrap();
    std::fs::create_dir(&private).unwrap();
    recover_in(&notes);
    assert!(private.exists() && root.path().join("first").exists());
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_running_operation_keeps_its_staging() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = stage(root.path(), &notes, ".oxyde-copy-running");
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert!(path.join("output").exists());
    drop(entry);
    assert_eq!(noted(&notes), 0);
}

#[test]
fn unknown_content_or_a_replaced_folder_is_left_in_place() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (foreign, entry) = stage(root.path(), &notes, ".oxyde-copy-foreign");
    std::fs::write(foreign.join("witness"), b"unowned").unwrap();
    end(entry);
    let (replaced, entry) = stage(root.path(), &notes, ".oxyde-copy-replaced");
    end(entry);
    // Moved away, not removed: a filesystem may reuse freed inodes for the new folder and pin.
    std::fs::rename(&replaced, root.path().join("original")).unwrap();
    std::fs::create_dir(&replaced).unwrap();
    std::fs::write(replaced.join(".pin"), b"").unwrap();
    std::fs::write(replaced.join("output"), b"someone else's").unwrap();
    let mut recovered = recover_in(&notes);
    recovered.kept.sort();
    assert!(recovered.removed.is_empty());
    assert_eq!(recovered.kept, [foreign.clone(), replaced.clone()]);
    assert_eq!(std::fs::read(foreign.join("witness")).unwrap(), b"unowned");
    assert_eq!(
        std::fs::read(replaced.join("output")).unwrap(),
        b"someone else's"
    );
    // Reported once: the notes are gone.
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_staging_on_an_unplugged_volume_is_cleaned_once_it_is_back() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let volume = root.path().join("volume");
    std::fs::create_dir(&volume).unwrap();
    let (path, entry) = stage(&volume, &notes, ".oxyde-copy-unplugged");
    end(entry);
    let away = root.path().join("away");
    std::fs::rename(&volume, &away).unwrap();
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert_eq!(noted(&notes), 1);
    std::fs::rename(&away, &volume).unwrap();
    let recovered = recover_in(&notes);
    assert_eq!(recovered.removed, std::slice::from_ref(&path));
    assert!(!path.exists());
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_partial_file_of_an_ended_process_is_removed() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = partial(root.path(), &notes, "copy.bin");
    end(entry);
    std::fs::write(root.path().join("witness"), b"unowned").unwrap();
    let recovered = recover_in(&notes);
    assert_eq!(recovered.removed, std::slice::from_ref(&path));
    assert!(recovered.kept.is_empty());
    assert!(!path.exists());
    assert_eq!(
        std::fs::read(root.path().join("witness")).unwrap(),
        b"unowned"
    );
    assert_eq!(noted(&notes), 0);
}

/// A native copy applies the source's creation date once its bytes are written.
#[cfg(target_os = "windows")]
fn apply_source_date(path: &Path) -> Option<std::time::SystemTime> {
    use std::os::windows::fs::FileTimesExt;
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    let source = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    file.set_times(std::fs::FileTimes::new().set_created(source))
        .unwrap();
    file.metadata().unwrap().created().ok()
}

#[cfg(target_os = "windows")]
#[test]
fn a_finished_copy_with_its_source_date_noted_is_removed() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, mut entry) = partial(root.path(), &notes, "copy.bin");
    let created = apply_source_date(&path);
    entry.update_created(created);
    end(entry);
    let recovered = recover_in(&notes);
    assert_eq!(recovered.removed, std::slice::from_ref(&path));
    assert!(!path.exists());
}

#[cfg(target_os = "windows")]
#[test]
fn a_finished_copy_whose_date_was_not_noted_is_kept() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = partial(root.path(), &notes, "copy.bin");
    apply_source_date(&path);
    end(entry);
    let recovered = recover_in(&notes);
    assert_eq!(recovered.kept, std::slice::from_ref(&path));
    assert!(path.exists());
}

#[test]
fn a_running_copy_keeps_its_partial_file() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = partial(root.path(), &notes, "copy.bin");
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert!(path.exists());
    drop(entry);
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_file_that_took_the_partial_files_name_is_kept() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = partial(root.path(), &notes, "copy.bin");
    end(entry);
    // Moved away, not removed: a filesystem may reuse a freed identifier.
    std::fs::rename(&path, root.path().join("original")).unwrap();
    std::fs::write(&path, b"the user's file").unwrap();
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty());
    assert_eq!(recovered.kept, std::slice::from_ref(&path));
    assert_eq!(std::fs::read(&path).unwrap(), b"the user's file");
    assert_eq!(noted(&notes), 0);
}

#[test]
fn a_partial_file_without_a_creation_date_is_kept() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let path = root.path().join("copy.bin");
    std::fs::write(&path, b"partial copy").unwrap();
    let identity = platform()
        .file_identity(&std::fs::File::open(&path).unwrap())
        .unwrap();
    end(write_file(&notes, &path, identity, None).unwrap());
    let recovered = recover_in(&notes);
    assert_eq!(recovered.kept, std::slice::from_ref(&path));
    assert!(path.exists());
}

#[test]
fn a_partial_file_whose_folder_went_away_waits_for_it() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let volume = root.path().join("volume");
    std::fs::create_dir(&volume).unwrap();
    let (path, entry) = partial(&volume, &notes, "copy.bin");
    end(entry);
    let away = root.path().join("away");
    std::fs::rename(&volume, &away).unwrap();
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert_eq!(noted(&notes), 1);
    std::fs::rename(&away, &volume).unwrap();
    let recovered = recover_in(&notes);
    assert_eq!(recovered.removed, std::slice::from_ref(&path));
    assert!(!path.exists());
}

#[test]
fn a_kept_files_note_is_emptied_and_serves_the_next_file() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (_, entry) = partial(root.path(), &notes, "first.bin");
    let note = entry.path.clone();
    drop(entry);
    assert_eq!(std::fs::metadata(&note).unwrap().len(), 0);
    let (_, entry) = partial(root.path(), &notes, "second.bin");
    assert_eq!(entry.path, note);
    assert!(std::fs::metadata(&note).unwrap().len() > 0);
    drop(entry);
    assert_eq!(std::fs::read_dir(&notes).unwrap().count(), 1);
}

#[test]
fn a_thread_removes_its_emptied_notes_when_it_ends() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let folder = root.path().to_path_buf();
    let worker_notes = notes.clone();
    std::thread::spawn(move || drop(partial(&folder, &worker_notes, "copy.bin").1))
        .join()
        .unwrap();
    assert_eq!(std::fs::read_dir(&notes).unwrap().count(), 0);
}

#[test]
fn an_emptied_note_left_by_an_ended_process_is_removed_without_a_report() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let (path, entry) = partial(root.path(), &notes, "kept.bin");
    let note = entry.path.clone();
    drop(entry);
    // The process ends without its thread's cleanup, as Oxyde's final exit does.
    super::SPARES.with(|spares| {
        spares.borrow_mut().drain(..).for_each(|mut spare| {
            drop(spare.lock.take());
            std::mem::forget(spare);
        })
    });
    assert!(note.exists());
    let recovered = recover_in(&notes);
    assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
    assert!(path.exists());
    assert!(!note.exists());
}

#[test]
fn the_notes_of_files_written_together_all_wait_to_be_settled() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let count = || std::fs::read_dir(&notes).unwrap().count();
    let names: Vec<_> = (0..super::SPARE_NOTES + 3)
        .map(|it| format!("{it}.bin"))
        .collect();
    let together: Vec<_> = names
        .iter()
        .map(|name| partial(root.path(), &notes, name))
        .collect();
    drop(together);
    assert_eq!(count(), names.len());
    super::settle_spares().unwrap();
    assert_eq!(count(), super::SPARE_NOTES);
}

#[test]
fn a_partial_file_of_an_administrator_is_told_until_it_goes() {
    use crate::closed_folder::{everywhere_at_home, Closed};
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let notes = closed.root.path().join("notes");
    let (left, other) = closed.opened(|| {
        let (path, entry) = partial(&closed.folder(), &notes, "left");
        end(entry);
        let (other, entry) = partial(&closed.folder(), &notes, "other");
        end(entry);
        // Another file took the name since.
        std::fs::rename(&other, closed.folder().join("moved")).unwrap();
        std::fs::write(&other, b"other").unwrap();
        (path, other)
    });
    let recovered = recover_in(&notes);
    assert_eq!(recovered.closed, std::slice::from_ref(&left));
    assert_eq!(recovered.kept, std::slice::from_ref(&other));
    assert!(left.exists() && other.exists());
    let again = recover_in(&notes);
    assert_eq!(again.closed, std::slice::from_ref(&left));
    assert!(again.kept.is_empty());
    closed.opened(|| std::fs::remove_file(&left).unwrap());
    assert!(recover_in(&notes).closed.is_empty());
    assert_eq!(noted(&notes), 0);
}

/// Once named, it may be the user's: completed under the same identity, or simply wanted.
#[test]
fn a_partial_file_once_told_is_never_removed() {
    use crate::closed_folder::{everywhere_at_home, Closed};
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let notes = closed.root.path().join("notes");
    let [completed, as_it_was] = closed.opened(|| {
        ["completed", "as it was"].map(|name| {
            let (path, entry) = partial(&closed.folder(), &notes, name);
            end(entry);
            path
        })
    });
    assert_eq!(recover_in(&notes).closed.len(), 2);
    closed.append("completed", b", and the rest");
    // Then the user is given the folder.
    closed.set(false);
    for _ in 0..2 {
        let recovered = recover_in(&notes);
        assert!(recovered.removed.is_empty() && recovered.kept.is_empty());
        assert_eq!(recovered.closed, std::slice::from_ref(&as_it_was));
        assert_eq!(noted(&notes), 1);
    }
    let whole = std::fs::read(&completed).unwrap();
    assert_eq!(whole, b"partial copy, and the rest");
    assert_eq!(std::fs::read(&as_it_was).unwrap(), b"partial copy");
}

#[test]
fn the_notes_emptied_for_moved_files_are_settled_once() {
    let root = Root::new();
    let notes = root.path().join("notes");
    let unsettled = || {
        super::SPARES.with(|spares| {
            let spares = spares.borrow();
            spares.iter().filter(|spare| spare.unsettled).count()
        })
    };
    for name in ["first.bin", "second.bin"] {
        drop(partial(root.path(), &notes, name).1);
        // The same note serves both files.
        assert_eq!(unsettled(), 1);
    }
    super::settle_spares().unwrap();
    assert_eq!(unsettled(), 0);
    drop(partial(root.path(), &notes, "third.bin").1);
    assert_eq!(unsettled(), 1);
}
