//! The same operation in the same surrogate process, without elevation: no prompt.
use super::*;
use std::fs;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::Shell::FileOperation;

/// For what only knows the trait.
pub(in super::super) fn unelevated_side() -> Arc<dyn Administrator> {
    Arc::new(unelevated())
}

pub(super) fn unelevated() -> Elevated {
    Elevated::start(|| unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_LOCAL_SERVER) })
        .unwrap()
}

fn kind(error: AdministratorError) -> std::io::ErrorKind {
    match error {
        AdministratorError::Failed(error) => error.kind(),
        error => panic!("{error:?}"),
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn one_operation_creates_renames_and_removes_and_returns_the_names() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let folder = root.path().join("Été.d");
    assert_eq!(side.create_folder(&folder).unwrap(), folder);
    assert!(folder.is_dir());
    let empty = folder.join("vide.txt");
    assert_eq!(side.create_file(&empty, None).unwrap(), empty);
    assert_eq!(fs::read(&empty).unwrap(), b"");
    let template = root.path().join("source.tmp");
    fs::write(&template, b"template").unwrap();
    let filled = folder.join("filled.docx");
    assert_eq!(side.create_file(&filled, Some(&template)).unwrap(), filled);
    assert_eq!(fs::read(&filled).unwrap(), b"template");
    // The extension belongs to the name, whatever Explorer hides.
    let renamed = folder.join("other.txt");
    assert_eq!(side.rename(&filled, &renamed, false).unwrap(), renamed);
    assert_eq!(names(&folder), ["other.txt", "vide.txt"]);
    let bare = root.path().join("bare");
    side.create_folder(&bare).unwrap();
    side.remove_empty_folder(&bare).unwrap();
    assert!(!bare.exists());
}

#[test]
fn a_taken_name_is_never_replaced() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let taken = root.path().join("taken.txt");
    fs::write(&taken, b"kept").unwrap();
    let source = root.path().join("source.txt");
    fs::write(&source, b"moved").unwrap();
    for made in [
        side.create_file(&taken, None).unwrap(),
        side.create_file(&taken, Some(&source)).unwrap(),
        side.create_folder(&taken).unwrap(),
        side.rename(&source, &taken, false).unwrap(),
    ] {
        assert_ne!(made, taken);
        assert!(made.exists(), "{}", made.display());
    }
    assert_eq!(fs::read(&taken).unwrap(), b"kept");
}

#[test]
fn case_alone_changes_without_a_number() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    for (old, new, directory) in [("a.txt", "A.txt", false), ("folder", "Folder", true)] {
        let old = root.path().join(old);
        if directory {
            fs::create_dir(&old).unwrap();
        } else {
            fs::write(&old, b"").unwrap();
        }
        let renamed = side.rename(&old, &root.path().join(new), true).unwrap();
        assert_eq!(renamed.file_name().unwrap(), new);
        assert!(names(root.path()).contains(&new.to_string()));
    }
    assert_eq!(names(root.path()).len(), 2);
}

#[test]
fn a_folder_that_holds_something_stays_whole() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let folder = root.path().join("folder");
    fs::create_dir_all(folder.join("inside")).unwrap();
    fs::write(folder.join("a.txt"), b"kept").unwrap();
    fs::write(folder.join("inside/b.txt"), b"kept").unwrap();
    let error = side.remove_empty_folder(&folder).unwrap_err();
    assert_eq!(kind(error), std::io::ErrorKind::DirectoryNotEmpty);
    assert_eq!(names(&folder), ["a.txt", "inside"]);
    assert!(folder.join("inside/b.txt").exists());
    // The operation still serves.
    fs::remove_dir_all(&folder).unwrap();
    side.create_folder(&folder).unwrap();
    assert!(folder.is_dir());
}

#[test]
fn names_the_shell_would_change_are_refused_before_any_effect() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let source = root.path().join("source.txt");
    fs::write(&source, b"").unwrap();
    for name in ["dot.", "space ", "stream:x"] {
        let path = root.path().join(name);
        assert_eq!(
            kind(side.create_folder(&path).unwrap_err()),
            std::io::ErrorKind::InvalidInput
        );
        assert_eq!(
            kind(side.rename(&source, &path, false).unwrap_err()),
            std::io::ErrorKind::InvalidInput
        );
    }
    assert_eq!(names(root.path()), ["source.txt"]);
}

#[test]
fn an_item_in_use_or_gone_says_so_and_changes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let source = root.path().join("source.txt");
    fs::write(&source, b"").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&source)
        .unwrap();
    let wanted = root.path().join("wanted.txt");
    match side.rename(&source, &wanted, false).unwrap_err() {
        AdministratorError::Failed(error) => assert_eq!(error.raw_os_error(), Some(32)),
        error => panic!("{error:?}"),
    }
    drop(held);
    assert_eq!(names(root.path()), ["source.txt"]);
    let gone = root.path().join("gone.txt");
    assert_eq!(
        kind(side.rename(&gone, &wanted, false).unwrap_err()),
        std::io::ErrorKind::NotFound
    );
}

#[test]
fn a_file_or_a_link_is_never_removed() {
    use super::super::windows_reparse_tests::junction;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let file = root.path().join("file.txt");
    fs::write(&file, b"kept").unwrap();
    let target = root.path().join("target");
    fs::create_dir(&target).unwrap();
    let link = root.path().join("link");
    junction(&link, &target);
    for item in [&file, &link] {
        let error = side.remove_empty_folder(item).unwrap_err();
        assert_eq!(kind(error), std::io::ErrorKind::NotADirectory);
    }
    assert_eq!(names(root.path()), ["file.txt", "link", "target"]);
    fs::remove_dir(&link).unwrap();
}

#[test]
fn the_folder_of_a_saved_page_is_an_item_like_any_other() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let (page, files) = (root.path().join("page.htm"), root.path().join("page_files"));
    fs::write(&page, b"<html>").unwrap();
    fs::create_dir(&files).unwrap();
    side.rename(&page, &root.path().join("other.htm"), false)
        .unwrap();
    assert_eq!(names(root.path()), ["other.htm", "page_files"]);
    fs::rename(root.path().join("other.htm"), &page).unwrap();
    side.remove_empty_folder(&files).unwrap();
    assert_eq!(names(root.path()), ["page.htm"]);
}

#[test]
fn what_the_elevated_side_reads_cannot_be_replaced_meanwhile() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let source = folder.join("source.txt");
    fs::write(&source, b"template").unwrap();
    let made = root.path().join("made.txt");
    // A program that could still write in it.
    let writer = fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&source)
        .unwrap();
    match side.create_file(&made, Some(&source)).unwrap_err() {
        AdministratorError::Failed(error) => assert_eq!(error.raw_os_error(), Some(32)),
        error => panic!("{error:?}"),
    }
    assert!(!made.exists());
    drop(writer);
    let held = HeldSource::new(&source).unwrap();
    fs::rename(&folder, root.path().join("moved")).unwrap_err();
    fs::remove_file(&source).unwrap_err();
    fs::write(&source, b"another").unwrap_err();
    // The copy itself still reads it.
    assert_eq!(side.create_file(&made, Some(&source)).unwrap(), made);
    held.check_copy(&made).unwrap();
    fs::write(&made, b"another.").unwrap();
    let error = held.check_copy(&made).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    drop(held);
    fs::rename(&folder, root.path().join("moved")).unwrap();
}

#[test]
fn a_side_that_no_longer_answers_is_given_up_and_begins_nothing_more() {
    let root = tempfile::tempdir().unwrap();
    let mut side = unelevated();
    side.patience = Duration::from_millis(200);
    let (release, released) = mpsc::channel::<()>();
    let error = side
        .run(side.patience, None, move |_| {
            let _ = released.recv();
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(error, AdministratorError::Lost(_)), "{error:?}");
    // Queued behind it, then given up in turn.
    let folder = root.path().join("folder");
    let error = side.create_folder(&folder).unwrap_err();
    assert!(matches!(error, AdministratorError::Lost(_)), "{error:?}");
    drop(release);
    side.patience = CHANGE_PATIENCE;
    side.run(side.patience, None, |_| Ok(())).unwrap();
    assert!(!folder.exists());

    // The Recycle Bin is waited for far longer, but not once cancelled.
    side.patience = Duration::from_millis(200);
    let control = BatchControl::default();
    let silent = |_: &Session| {
        std::thread::sleep(Duration::from_millis(900));
        Ok(())
    };
    side.run(BIN_PATIENCE, Some(&control), silent).unwrap();
    control
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let (release, released) = mpsc::channel::<()>();
    let error = side.run(BIN_PATIENCE, Some(&control), move |_| {
        let _ = released.recv();
        Ok(())
    });
    assert!(matches!(error, Err(AdministratorError::Lost(_))));
    drop(release);

    let error = Elevated::start_within(Duration::from_millis(50), || {
        std::thread::sleep(Duration::from_millis(500));
        Err(windows::Win32::Foundation::E_FAIL.into())
    })
    .err()
    .unwrap();
    assert!(matches!(
        errors::not_started(error),
        AdministratorError::Unavailable(_)
    ));
}

#[test]
fn only_a_missing_right_is_in_reach() {
    use super::super::windows_closed_folder_tests::{ClosedFolder, OPEN};
    if super::super::windows_instance::elevated() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let closed = ClosedFolder::new(&folder);
    closed.set(OPEN);
    let item = folder.join("item.txt");
    fs::write(&item, b"").unwrap();
    let add = ProtectedChange::AddFile { folder: &folder };
    let rename = ProtectedChange::Rename { item: &item };
    assert!(!reach(add) && !reach(rename));
    closed.set(super::super::windows_closed_folder_tests::CLOSED);
    assert!(reach(add) && reach(rename));
    assert!(reach(ProtectedChange::AddFolder { folder: &folder }));
    // An archive is not a folder.
    assert!(!reach(ProtectedChange::AddFile { folder: &item }));
    closed.set(OPEN);
    // A folder in use refuses a new name without any right missing.
    let inside = fs::File::open(&item).unwrap();
    let moved = fs::rename(&folder, root.path().join("moved")).unwrap_err();
    assert_eq!(moved.raw_os_error(), Some(5));
    assert!(!reach(ProtectedChange::Rename { item: &folder }));
    drop(inside);
    assert!(!reach(ProtectedChange::AddFile {
        folder: Path::new(r"\\localhost\C$\Windows")
    }));
    assert!(!reach(ProtectedChange::AddFile {
        folder: &root.path().join("gone")
    }));
}

/// An empty folder becomes a junction without a right on its parents: nothing is asked for
/// one the user could turn into another.
#[test]
fn a_folder_the_user_could_make_a_link_is_out_of_reach() {
    use super::super::windows_closed_folder_tests::{ClosedFolder, ATTRIBUTES, CLOSED};
    use super::super::windows_reparse_tests::{junction, Retarget};
    if super::super::windows_instance::elevated() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let item = folder.join("item.txt");
    fs::write(&item, b"").unwrap();
    let closed = ClosedFolder::new(&folder);
    closed.set(ATTRIBUTES);
    let add = ProtectedChange::AddFile { folder: &folder };
    assert!(!reach(add));
    // Their own item can be taken away: it does not keep the folder from being empty.
    assert!(!reach(ProtectedChange::Rename { item: &item }));
    drop(closed);
    // Merely denied to its owner, who can open it again.
    let output = std::process::Command::new("icacls")
        .arg(&folder)
        .args(["/deny", "*S-1-1-0:(WD,AD,WA)"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(!reach(add));
    drop(ClosedFolder::new(&folder));

    // What the rule is for, and what the closed folder does refuse.
    let emptied = root.path().join("emptied");
    fs::create_dir(&emptied).unwrap();
    let elsewhere = root.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let template = root.path().join("template");
    junction(&template, &elsewhere);
    let closed = ClosedFolder::new(&emptied);
    assert!(reach(ProtectedChange::AddFile { folder: &emptied }));
    closed.set(ATTRIBUTES);
    Retarget::new(&emptied, &template).apply();
    assert!(fs::symlink_metadata(&emptied).unwrap().is_symlink());
    closed.set(CLOSED);
    drop(closed);
    for link in [emptied, template] {
        fs::remove_dir(link).unwrap();
    }
}

/// Recycled whole for what it holds, an item leaves behind a folder of the user.
#[test]
fn a_folder_whose_item_is_recycled_cannot_become_a_link_meanwhile() {
    use super::super::windows_reparse_tests::{junction, Retarget};
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    let elsewhere = root.path().join("elsewhere");
    fs::create_dir(&folder).unwrap();
    fs::create_dir(&elsewhere).unwrap();
    let template = root.path().join("template");
    junction(&template, &elsewhere);
    let item = folder.join("item");
    if !super::super::windows_instance::elevated() {
        assert!(reach(ProtectedChange::RemoveHolder { item: &item }));
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert!(!reach(ProtectedChange::RemoveHolder { item: &windows }));
    }
    let anchor = Anchor::new(&folder).unwrap();
    let link = Retarget::new(&folder, &template);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| link.apply())).is_err());
    assert!(fs::rename(&folder, root.path().join("moved")).is_err());
    let held = folder.join(&names(&folder)[0]);
    assert!(fs::remove_file(held).is_err());
    drop(anchor);
    assert!(names(&folder).is_empty());
    link.apply();
    assert!(fs::symlink_metadata(&folder).unwrap().is_symlink());
    for link in [folder, template] {
        fs::remove_dir(link).unwrap();
    }
}

fn copies(root: &Path, names: &[&str]) -> Vec<ProtectedCopy> {
    let copy = |name: &&str| {
        let source = root.join("sources").join(name);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, name.as_bytes()).unwrap();
        ProtectedCopy {
            private: false,
            mode: None,
            file: Arc::new(fs::File::open(&source).unwrap()),
            source: super::super::windows_final_path::canonicalize(&source).unwrap(),
            path: root.join("made").join(name),
        }
    };
    fs::create_dir_all(root.join("made/below")).unwrap();
    names.iter().map(copy).collect()
}

fn done(outcomes: &[BatchOutcome]) -> Vec<bool> {
    let done = |outcome: &BatchOutcome| matches!(outcome, BatchOutcome::Done(_));
    outcomes.iter().map(done).collect()
}

#[test]
fn a_batch_copies_each_file_and_tells_the_names_it_gave() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let files = copies(root.path(), &["a.txt", "Été.lnk", "c.txt", "below/a.txt"]);
    fs::write(root.path().join("made/c.txt"), b"kept").unwrap();
    let control = Arc::new(BatchControl::default());
    let outcomes = side.copy_files(files.clone(), &control);
    assert_eq!(done(&outcomes), [true; 4], "{outcomes:?}");
    for (outcome, copy) in outcomes.iter().zip(&files) {
        let BatchOutcome::Done(made) = outcome else {
            unreachable!()
        };
        assert_eq!(fs::read(made).unwrap(), fs::read(&copy.source).unwrap());
        assert_eq!(*made == copy.path, !copy.path.ends_with("made/c.txt"));
        let modified = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(modified(made), modified(&copy.source));
    }
    assert_eq!(fs::read(root.path().join("made/c.txt")).unwrap(), b"kept");
    let written: u64 = files
        .iter()
        .map(|it| it.file.metadata().unwrap().len())
        .sum();
    assert_eq!(
        control.bytes.load(std::sync::atomic::Ordering::Relaxed),
        written
    );
}

#[test]
fn a_refusal_in_a_batch_leaves_the_next_ones_out_and_the_operation_serves_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let mut files = copies(root.path(), &["a.txt", "b.txt", "c.txt"]);
    let folder = root.path().join("missing");
    files[1].path = folder.join("b.txt");
    let control = Arc::new(BatchControl::default());
    let outcomes = side.copy_files(files.clone(), &control);
    assert_eq!(done(&outcomes), [true, false, false], "{outcomes:?}");
    assert!(
        matches!(outcomes[1], BatchOutcome::Failed(_)),
        "{outcomes:?}"
    );
    assert!(
        matches!(outcomes[2], BatchOutcome::NotReached),
        "{outcomes:?}"
    );
    // One held by a program that could write in it.
    files.remove(0);
    let writer = fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&files[1].source)
        .unwrap();
    fs::create_dir(&folder).unwrap();
    let outcomes = side.copy_files(files.clone(), &control);
    assert_eq!(done(&outcomes), [true, false], "{outcomes:?}");
    drop(writer);
    let outcomes = side.copy_files(files.split_off(1), &control);
    assert_eq!(done(&outcomes), [true], "{outcomes:?}");
}

#[test]
fn a_cancelled_batch_begins_nothing_more_and_the_operation_still_serves() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let files = copies(root.path(), &["a.txt", "b.txt"]);
    let control = Arc::new(BatchControl::default());
    control
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let outcomes = side.copy_files(files.clone(), &control);
    let left = |outcome: &BatchOutcome| matches!(outcome, BatchOutcome::NotReached);
    assert!(outcomes.iter().all(left), "{outcomes:?}");
    assert_eq!(names(&root.path().join("made")), ["below"]);
    let outcomes = side.copy_files(files, &Arc::new(BatchControl::default()));
    assert_eq!(done(&outcomes), [true, true], "{outcomes:?}");
}

#[test]
fn a_paused_batch_waits_without_being_given_up() {
    let root = tempfile::tempdir().unwrap();
    let mut side = unelevated();
    // Windows takes a second to begin while the other tests use it.
    side.patience = Duration::from_secs(4);
    let files = copies(root.path(), &["a.txt"]);
    let control = Arc::new(BatchControl::default());
    let pause = control.pause.clone();
    pause.store(true, std::sync::atomic::Ordering::Relaxed);
    let resumed = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5500));
        pause.store(false, std::sync::atomic::Ordering::Relaxed);
    });
    let outcomes = side.copy_files(files, &control);
    assert_eq!(done(&outcomes), [true], "{outcomes:?}");
    resumed.join().unwrap();
}

#[test]
fn a_file_is_removed_only_when_it_is_the_one_proved() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let control = Arc::new(BatchControl::default());
    let removal = |name: &str| {
        let path = root.path().join(name);
        fs::write(&path, name).unwrap();
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 4)
            .open(&path)
            .unwrap();
        let metadata = file.metadata().unwrap();
        ProtectedRemoval {
            path,
            checked: Some((metadata.len(), metadata.modified().unwrap())),
            file: Arc::new(file),
        }
    };
    let files = vec![removal("a.txt"), removal("b.txt")];
    let outcomes = side.remove_files(files, &control);
    assert_eq!(done(&outcomes), [true, true], "{outcomes:?}");
    assert!(names(root.path()).is_empty());
    let (mut other, last) = (removal("c.txt"), removal("d.txt"));
    other.path = root.path().join("d.txt");
    let outcomes = side.remove_files(vec![other, last], &control);
    assert_eq!(done(&outcomes), [false, false], "{outcomes:?}");
    assert_eq!(names(root.path()), ["c.txt", "d.txt"]);
    // Nor one written since it was checked, or by a program that holds it.
    let written = removal("e.txt");
    fs::write(&written.path, "e.txt and more").unwrap_err();
    let mut writer = fs::OpenOptions::new();
    let (path, checked) = (written.path.clone(), written.checked);
    drop(written);
    let writer = writer.write(true).share_mode(7).open(&path).unwrap();
    let again = || ProtectedRemoval {
        file: Arc::new(entry(&path).unwrap()),
        path: path.clone(),
        checked,
    };
    assert_eq!(done(&side.remove_files(vec![again()], &control)), [false]);
    drop(writer);
    fs::write(&path, "e.txt and more").unwrap();
    assert_eq!(done(&side.remove_files(vec![again()], &control)), [false]);
    assert!(path.exists());
    fs::remove_file(&path).unwrap();
    // Nor a folder.
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let held = Arc::new(entry(&folder).unwrap());
    let outcomes = side.remove_files(
        vec![ProtectedRemoval {
            path: folder.clone(),
            file: held,
            checked: None,
        }],
        &control,
    );
    assert_eq!(done(&outcomes), [false], "{outcomes:?}");
    assert!(folder.is_dir());
}

#[test]
fn a_replacement_takes_the_name_of_the_file_before() {
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let (new, old) = (root.path().join(".a.tmp"), root.path().join("a.txt"));
    fs::write(&new, b"new").unwrap();
    fs::write(&old, b"old").unwrap();
    let mut permissions = fs::metadata(&old).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&old, permissions).unwrap();
    side.replace_file(&new, &old).unwrap();
    assert_eq!(fs::read(&old).unwrap(), b"new");
    assert_eq!(names(root.path()), ["a.txt"]);
    // Refused, both stay.
    fs::write(&new, b"newer").unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&old)
        .unwrap();
    side.replace_file(&new, &old).unwrap_err();
    drop(held);
    assert_eq!(fs::read(&old).unwrap(), b"new");
    assert_eq!(fs::read(&new).unwrap(), b"newer");
}

/// Needs UAC, whose prompt it shows, and changes `OXYDE_ADMIN_TEST_FOLDER`, an empty folder of
/// the administrators': run by hand, in Windows Sandbox or a virtual machine.
#[test]
#[ignore]
fn windows_changes_a_protected_folder_as_administrator() {
    let folder = PathBuf::from(std::env::var_os("OXYDE_ADMIN_TEST_FOLDER").unwrap());
    fs::write(folder.join("refused"), b"").unwrap_err();
    assert!(reach(ProtectedChange::AddFile { folder: &folder }));
    let side = ask(None).unwrap();
    let mine = tempfile::tempdir().unwrap();
    let source = mine.path().join("source.htm");
    fs::write(&source, b"<html>").unwrap();
    let (page, files) = (folder.join("page.htm"), folder.join("page_files"));
    assert_eq!(side.create_file(&page, Some(&source)).unwrap(), page);
    assert_eq!(fs::read(&page).unwrap(), b"<html>");
    assert!(reach(ProtectedChange::Rename { item: &page }));
    // The source is held by the user's side while the elevated one reads it.
    let held = HeldSource::new(&source).unwrap();
    fs::rename(mine.path(), mine.path().with_extension("moved")).unwrap_err();
    side.create_file(&folder.join("copy.htm"), Some(&source))
        .unwrap();
    drop(held);
    side.create_folder(&files).unwrap();
    assert_eq!(
        kind(side.remove_empty_folder(&page).unwrap_err()),
        std::io::ErrorKind::NotADirectory
    );
    {
        // Held as for an Undo, with the folder itself.
        let parents = HeldParents::new(&files).unwrap();
        let _held = super::super::windows_source_selection::track(parents.directory(), &files);
        side.remove_empty_folder(&files).unwrap();
    }
    assert_eq!(names(&folder), ["copy.htm", "page.htm"]);
    side.create_folder(&files).unwrap();
    let renamed = folder.join("other.htm");
    assert_eq!(side.rename(&page, &renamed, false).unwrap(), renamed);
    assert_eq!(names(&folder), ["copy.htm", "other.htm", "page_files"]);
}

/// Windows calls so when it cannot tell what it made: nothing says it is the item asked.
#[test]
fn a_copy_done_without_a_name_is_not_taken_for_the_one_asked() {
    let path = Path::new(r"\\?\C:\folder\a.txt");
    let receipt = Arc::new(Mutex::new(Receipt::default()));
    let sink: IFileOperationProgressSink = Sink(receipt.clone()).into();
    let awaited = vec![named(path, 1)];
    let expected = sink::locked(&receipt).expect(Change::Copy, awaited, None);
    expected.unwrap();
    let name = HSTRING::from("a.txt");
    unsafe {
        sink.PreCopyItem(0, None, None, &name).unwrap();
        sink.PostCopyItem(0, None, None, &name, windows::Win32::Foundation::S_OK, None)
            .unwrap();
    }
    for numbered in [true, false] {
        let mut told = sink::locked(&receipt);
        let mut outcomes = told.outcomes(Some(Ok(())), &|_, name| given(path, name, numbered));
        match outcomes.pop() {
            Some(BatchOutcome::Failed(AdministratorError::Unnamed(asked))) if numbered => {
                assert_eq!(asked, r"C:\folder\a.txt");
            }
            // Nothing else can bear the name then.
            Some(BatchOutcome::Done(made)) if !numbered => assert_eq!(made, path),
            other => panic!("{other:?}"),
        }
    }
}

/// Nobody waits for it any more: written on, it would pass for a file of the user.
#[test]
fn a_file_under_way_stops_once_given_up() {
    for names in [&["a.txt"][..], &["a.txt", "b.txt"]] {
        let receipt = Arc::new(Mutex::new(Receipt::default()));
        let sink: IFileOperationProgressSink = Sink(receipt.clone()).into();
        let awaited = names.iter().map(|name| named(Path::new(name), 100));
        let expected = sink::locked(&receipt).expect(Change::Copy, awaited.collect(), None);
        expected.unwrap();
        unsafe {
            sink.PreCopyItem(0, None, None, &HSTRING::from("a.txt"))
                .unwrap();
            sink.UpdateProgress(10, 5).unwrap();
            sink::locked(&receipt).give_up();
            sink.UpdateProgress(10, 6).unwrap_err();
        }
    }
}

fn proved(path: &Path) -> ProtectedRemoval {
    ProtectedRemoval {
        file: Arc::new(entry(path).unwrap()),
        checked: None,
        path: path.to_path_buf(),
    }
}

/// Never in the user's bin once the test ends.
struct Recycled(PathBuf);

impl Drop for Recycled {
    fn drop(&mut self) {
        let name = self.0.file_name().unwrap().to_string_lossy();
        let record = self.0.with_file_name(name.replacen("$R", "$I", 1));
        let _ = fs::remove_file(record);
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn recycled(outcomes: Vec<BatchOutcome>) -> Vec<Recycled> {
    let place = |outcome| match outcome {
        BatchOutcome::Done(path) => Recycled(path),
        outcome => panic!("{outcome:?}"),
    };
    outcomes.into_iter().map(place).collect()
}

#[test]
fn recycled_items_go_whole_to_the_bin_tell_where_and_come_back() {
    use super::super::windows_reparse_tests::junction;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let control = Arc::new(BatchControl::default());
    let folder = root.path().join("folder");
    fs::create_dir_all(folder.join("inside")).unwrap();
    fs::write(folder.join("inside/a.txt"), b"a").unwrap();
    let (first, last) = (root.path().join("first.txt"), root.path().join("last.txt"));
    fs::write(&first, b"first").unwrap();
    fs::write(&last, b"last").unwrap();
    let target = root.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept.txt"), b"kept").unwrap();
    let link = root.path().join("link");
    junction(&link, &target);
    let paths = [&first, &folder, &link, &last];
    let proofs: Vec<_> = paths.iter().map(|path| proved(path)).collect();
    let bin = recycled(side.recycle(proofs.clone(), &control));
    assert_eq!(names(root.path()), ["target"]);
    assert_eq!(names(&target), ["kept.txt"]);
    for (item, proof) in bin.iter().zip(&proofs) {
        let identity = |file: &fs::File| super::super::platform().file_identity(file).unwrap();
        assert_eq!(identity(&entry(&item.0).unwrap()), identity(&proof.file));
    }
    drop(proofs);
    assert_eq!(side.restore(&bin[1].0, &folder).unwrap(), folder);
    assert_eq!(fs::read(folder.join("inside/a.txt")).unwrap(), b"a");
    // A name taken meanwhile is never replaced.
    fs::write(&first, b"another").unwrap();
    let made = side.restore(&bin[0].0, &first).unwrap();
    assert_ne!(made, first);
    assert_eq!(fs::read(&made).unwrap(), b"first");
    assert_eq!(fs::read(&first).unwrap(), b"another");
    drop(bin);
    assert_eq!(names(&target), ["kept.txt"]);
}

#[test]
fn a_folder_that_could_become_a_link_is_held_while_its_item_is_recycled() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let item = folder.join("item.txt");
    fs::write(&item, b"item").unwrap();
    let control = Arc::new(BatchControl::default());
    let pause = control.pause.clone();
    pause.store(true, std::sync::atomic::Ordering::Relaxed);
    let seen = std::thread::spawn(move || {
        let held = |name: &String| name.starts_with(".oxyde-recycle-");
        let held = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            names(&folder).iter().any(held)
        });
        pause.store(false, std::sync::atomic::Ordering::Relaxed);
        (held, folder)
    });
    let _bin = recycled(unelevated().recycle(vec![proved(&item)], &control));
    let (held, folder) = seen.join().unwrap();
    assert!(held);
    assert!(names(&folder).is_empty());
}

#[test]
fn a_folder_in_use_or_another_item_is_not_recycled() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let control = Arc::new(BatchControl::default());
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let inside = folder.join("inside.txt");
    fs::write(&inside, b"kept").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&inside)
        .unwrap();
    let after = root.path().join("after.txt");
    fs::write(&after, b"kept").unwrap();
    let outcomes = side.recycle(vec![proved(&folder), proved(&after)], &control);
    assert!(
        matches!(
            &outcomes[..],
            [BatchOutcome::Failed(_), BatchOutcome::NotReached]
        ),
        "{outcomes:?}"
    );
    drop(held);
    assert_eq!(fs::read(&inside).unwrap(), b"kept");
    let proof = proved(&after);
    fs::rename(&after, root.path().join("moved.txt")).unwrap();
    fs::write(&after, b"another").unwrap();
    let mut outcomes = side.recycle(vec![proof], &control);
    let BatchOutcome::Failed(error) = outcomes.remove(0) else {
        panic!("another item went");
    };
    assert_eq!(kind(error), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&after).unwrap(), b"another");
}

#[test]
fn only_the_link_is_removed() {
    use super::super::windows_reparse_tests::junction;
    let root = tempfile::tempdir().unwrap();
    let side = unelevated();
    let target = root.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept.txt"), b"kept").unwrap();
    let link = root.path().join("link");
    junction(&link, &target);
    let control = Arc::new(BatchControl::default());
    let outcomes = side.remove_files(vec![proved(&link)], &control);
    assert_eq!(done(&outcomes), [true], "{outcomes:?}");
    assert_eq!(names(root.path()), ["target"]);
    assert_eq!(names(&target), ["kept.txt"]);
}

#[test]
fn a_system_folder_is_out_of_reach_but_not_what_it_holds() {
    if super::super::windows_instance::elevated() {
        return;
    }
    let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let remove = |item: &Path| reach(ProtectedChange::Remove { item });
    assert!(!remove(&windows) && !remove(&windows.join(r"..\Windows")));
    assert!(!remove(windows.ancestors().last().unwrap()));
    assert!(!remove(&windows.join("System32")) && !remove(&windows.join("WinSxS")));
    assert!(remove(&windows.join("explorer.exe")));
}

#[test]
fn where_another_account_may_be_typed_nothing_goes_to_the_bin() {
    for (mode, consent, another) in [
        (None, None, false),
        (Some(1), Some(5), false),
        (Some(0), Some(2), false),
        (Some(2), Some(5), true),
        (Some(1), Some(1), true),
        (None, Some(3), true),
    ] {
        assert_eq!(another_may_approve(mode, consent), another);
    }
}

#[test]
fn a_volume_is_told_from_a_link_to_a_folder() {
    use super::super::windows_reparse_tests::junction;
    let root = tempfile::tempdir().unwrap();
    let (folder, link) = (root.path().join("folder"), root.path().join("link"));
    fs::create_dir(&folder).unwrap();
    junction(&link, &folder);
    let volume = |path: &Path| super::super::windows_links::is_volume(&entry(path).unwrap());
    assert!(!volume(&folder).unwrap() && !volume(&link).unwrap());
    // As Windows mounts one.
    let drive = std::env::var("SystemDrive").unwrap();
    let told = std::process::Command::new("mountvol")
        .args([&format!("{drive}\\"), "/L"])
        .output()
        .unwrap();
    let mounted = root.path().join("mounted");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&mounted)
        .arg(String::from_utf8_lossy(&told.stdout).trim())
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(volume(&mounted).unwrap());
    fs::remove_dir(&mounted).unwrap();
}
