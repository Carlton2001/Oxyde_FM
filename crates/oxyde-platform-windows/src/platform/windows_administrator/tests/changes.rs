//! The same operation in the same surrogate process, without elevation: no prompt.
use super::*;
use oxyde_platform_api::systems::path_parents::HeldParents;
use std::fs;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::Shell::FileOperation;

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
        .run(move |_| {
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
    side.run(|_| Ok(())).unwrap();
    assert!(!folder.exists());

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
