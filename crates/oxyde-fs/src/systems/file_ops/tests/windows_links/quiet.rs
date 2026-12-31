//! The links Windows keeps for old programs, as `My Music` in Documents: they never ask, and
//! only leave a folder with it.
use super::*;
use std::time::SystemTime;

/// A folder as Documents, holding `names` and `My Music`, which leads to `leads`.
fn documents(folder: &Path, names: &[&str], leads: &Path) {
    fs::create_dir_all(folder).unwrap();
    for name in names {
        fs::write(folder.join(name), name).unwrap();
    }
    let plain = folder.with_extension("junction");
    junction(&plain, leads);
    let music = folder.join("My Music");
    compatibility_link(&music, &plain);
    fs::remove_dir(plain).unwrap();
    close(&music);
}

/// All that Undo gives back of one, its creation date aside.
fn state(link: &Path) -> (LinkTarget, u32, SystemTime, bool) {
    use std::os::windows::fs::MetadataExt;
    let metadata = link.symlink_metadata().unwrap();
    let modified = metadata.modified().unwrap();
    (
        read(link),
        metadata.file_attributes(),
        modified,
        closed(link),
    )
}

/// Merges `folders`, without their `a.txt`.
fn merging(folders: &[&Path]) -> Option<HashMap<String, ConflictAction>> {
    let mut answers = replace(folders)?;
    for folder in folders {
        let skipped = folder.join("a.txt").to_string_lossy().into();
        answers.insert(skipped, ConflictAction::Skip);
    }
    Some(answers)
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[::core::prelude::v1::test]
fn one_never_stops_a_move_nor_keeps_its_folder() {
    let fixture = Fixture::new();
    let (folder, target) = (fixture.folder(), fixture.target());
    let moved = target.join("folder");
    fs::create_dir(&moved).unwrap();
    fs::write(moved.join("My Music"), b"another").unwrap();
    let folders = replace(&[&folder]);
    Transfer::replacing(FileOpType::Move, vec![folder.clone()], &target, folders).completed();
    assert!(gone(&folder));
    assert_eq!(fs::read(moved.join("My Music")).unwrap(), b"another");
    fixture.outside_is_untouched();
}

#[::core::prelude::v1::test]
fn one_whose_name_is_taken_stays_in_a_folder_that_stays() {
    let root = Root::new();
    let (source, target) = (root.path().join("Documents"), root.path().join("target"));
    let (own, other) = (root.path().join("own"), root.path().join("other"));
    fs::create_dir(&own).unwrap();
    fs::create_dir(&other).unwrap();
    documents(&source, &["a.txt", "b.txt"], &own);
    documents(&source.join("sub"), &["c.txt"], &own);
    let merged = target.join("Documents");
    documents(&merged, &["a.txt"], &other);
    documents(&merged.join("sub"), &[], &other);
    let (kept, taken) = (
        read(&source.join("My Music")),
        read(&merged.join("My Music")),
    );
    let folders = merging(&[&source]);
    Transfer::replacing(FileOpType::Move, vec![source.clone()], &target, folders);
    assert_eq!(names(&source), ["My Music", "a.txt"]);
    assert_eq!(read(&source.join("My Music")), kept);
    assert_eq!(names(&merged), ["My Music", "a.txt", "b.txt", "sub"]);
    assert_eq!(read(&merged.join("My Music")), taken);
    assert_eq!(names(&merged.join("sub")), ["My Music", "c.txt"]);
}

#[::core::prelude::v1::test]
fn two_folders_of_one_name_move_together() {
    for kind in [FileOpType::Move, FileOpType::Copy] {
        let root = Root::new();
        let target = root.path().join("target");
        fs::create_dir(&target).unwrap();
        let sources = ["x", "y"].map(|name| root.path().join(name).join("Documents"));
        documents(&sources[0], &["a.txt"], root.path());
        documents(&sources[1], &["b.txt"], &target);
        // Where nobody keeps the name for old programs, a file of the other folder has it.
        fs::create_dir(sources[1].join("sub")).unwrap();
        fs::write(sources[1].join("sub/My Music"), b"a file").unwrap();
        documents(&sources[0].join("sub"), &[], root.path());
        let first = read(&sources[0].join("My Music"));
        Transfer::run(kind.clone(), sources.to_vec(), &target).completed();
        let merged = target.join("Documents");
        assert_eq!(fs::read(merged.join("sub/My Music")).unwrap(), b"a file");
        if kind == FileOpType::Copy {
            assert_eq!(names(&merged), ["a.txt", "b.txt", "sub"]);
            continue;
        }
        assert_eq!(names(&merged), ["My Music", "a.txt", "b.txt", "sub"]);
        assert_eq!(read(&merged.join("My Music")), first);
        assert!(sources.iter().all(|source| gone(source)));
    }
}

#[::core::prelude::v1::test]
fn those_chosen_themselves_are_links_like_any_other() {
    let root = Root::new();
    let (folder, target) = (root.path().join("Documents"), root.path().join("target"));
    fs::create_dir(&target).unwrap();
    documents(&folder, &["data.txt"], root.path());
    documents(&root.path().join("x"), &[], &target);
    let (music, pictures) = (folder.join("My Music"), folder.join("My Pictures"));
    fs::rename(root.path().join("x/My Music"), &pictures).unwrap();
    let chosen = vec![music.clone(), pictures.clone()];
    let transfer = Transfer::run(FileOpType::Copy, chosen.clone(), &target).completed();
    for link in &chosen {
        assert_eq!(read(&target.join(link.file_name().unwrap())), read(link));
    }
    transfer.undo();
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    Transfer::run(FileOpType::Copy, vec![music.clone()], &target).completed();
    assert_eq!(read(&target.join("My Music")), read(&music));
}

/// It holds no link.
#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn native_ones_leave_for_wsl_only_with_their_folder() {
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let wsl = tempfile::tempdir_in(format!(r"\\wsl.localhost\{distribution}\var\tmp")).unwrap();
    refused_by(wsl.path());
}

#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_EXFAT, a folder on an exFAT volume"]
fn native_ones_leave_for_exfat_only_with_their_folder() {
    let volume = std::env::var_os("OXYDE_TEST_EXFAT").expect("set OXYDE_TEST_EXFAT");
    refused_by(tempfile::tempdir_in(volume).unwrap().path());
}

/// Without elevation, no program creates one on the share of its own computer. An elevated
/// session does, as on the machines of GitHub: there it moves like any other link.
#[::core::prelude::v1::test]
fn ones_leave_for_a_share_with_their_folder() {
    let elevated = !platform().administrator_reach(crate::platform::ProtectedChange::AddFile {
        folder: Path::new(r"C:\Windows"),
    });
    if elevated {
        return;
    }
    let root = Root::new();
    let local = root.path().to_str().unwrap().replacen(":\\", "$\\", 1);
    let share = PathBuf::from(format!(r"\\localhost\{local}"));
    if share.read_dir().is_ok() {
        refused_by(&share);
    }
}

/// Moves to `target`, where links may not exist, a folder that empties and one that keeps a
/// file.
fn refused_by(target: &Path) {
    let root = Root::new();
    let (whole, partial) = (root.path().join("whole"), root.path().join("partial"));
    documents(&whole, &["a.txt"], root.path());
    documents(&whole.join("sub"), &[], &whole);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let links = [whole.join("My Music"), whole.join("sub/My Music")];
    let before = links.each_ref().map(|link| state(link));
    documents(&partial, &["a.txt", "b.txt"], root.path());
    fs::create_dir(target.join("partial")).unwrap();
    fs::write(target.join("partial/a.txt"), b"there before").unwrap();
    let sources = vec![whole.clone(), partial.clone()];
    let folders = merging(&[&partial]);
    let transfer = Transfer::replacing(FileOpType::Move, sources, target, folders);
    assert!(gone(&whole));
    assert_eq!(names(&partial), ["My Music", "a.txt"]);
    assert_eq!(fs::read(target.join("whole/a.txt")).unwrap(), b"a.txt");
    assert_eq!(fs::read(target.join("partial/b.txt")).unwrap(), b"b.txt");
    for _ in 0..2 {
        transfer.undo();
        assert_eq!(fs::read(whole.join("a.txt")).unwrap(), b"a.txt");
        assert_eq!(names(&whole), ["My Music", "a.txt", "sub"]);
        assert_eq!(names(&partial), ["My Music", "a.txt", "b.txt"]);
        assert_eq!(links.each_ref().map(|link| state(link)), before);
        assert!(gone(&target.join("whole")));
        transfer.redo();
        assert!(gone(&whole));
        assert_eq!(names(&partial), ["My Music", "a.txt"]);
        assert_eq!(names(&target.join("whole")), ["a.txt", "sub"]);
    }
}

/// `Documents`, which holds `b.txt` and `My Music`, moved where another has that name.
fn left_behind() -> (Root, PathBuf, Transfer) {
    let root = Root::new();
    let (source, target) = (root.path().join("Documents"), root.path().join("target"));
    documents(&source, &["b.txt"], root.path());
    documents(&target.join("Documents"), &[], &target);
    let folders = replace(&[&source]);
    let transfer =
        Transfer::replacing(FileOpType::Move, vec![source.clone()], &target, folders).completed();
    assert!(gone(&source));
    (root, source, transfer)
}

#[::core::prelude::v1::test]
fn one_whose_name_was_taken_comes_back_with_its_folder() {
    let (root, source, transfer) = left_behind();
    let taken = root.path().join("target/Documents/My Music");
    let kept = state(&taken);
    transfer.undo();
    assert_eq!(names(&source), ["My Music", "b.txt"]);
    assert!(closed(&source.join("My Music")));
    assert_ne!(read(&source.join("My Music")), kept.0);
    // Deleted since by the user: the redo has nothing to remove, and Undo makes it again.
    fs::remove_dir(source.join("My Music")).unwrap();
    transfer.redo();
    assert!(gone(&source));
    transfer.undo();
    assert_eq!(names(&source), ["My Music", "b.txt"]);
    assert_eq!(state(&taken), kept);
}

#[::core::prelude::v1::test]
fn a_redo_leaves_the_folder_that_holds_something_else_since_with_its_links() {
    let (_root, source, transfer) = left_behind();
    transfer.undo();
    let before = state(&source.join("My Music"));
    fs::write(source.join("new"), b"new").unwrap();
    transfer.redo();
    assert_eq!(names(&source), ["My Music", "new"]);
    assert_eq!(state(&source.join("My Music")), before);
    transfer.undo();
    assert_eq!(names(&source), ["My Music", "b.txt", "new"]);
    assert_eq!(state(&source.join("My Music")), before);
}

#[::core::prelude::v1::test]
fn a_redo_never_removes_what_took_the_name_of_a_link_since() {
    let (root, source, transfer) = left_behind();
    let music = source.join("My Music");
    transfer.undo();
    fs::remove_dir(&music).unwrap();
    junction(&music, &root.path().join("target"));
    let another = read(&music);
    transfer.redo();
    assert_eq!(names(&source), ["My Music"]);
    assert_eq!(read(&music), another);
    transfer.undo();
    assert_eq!(names(&source), ["My Music", "b.txt"]);
    assert_eq!(read(&music), another);

    fs::remove_dir(&music).unwrap();
    fs::create_dir(&music).unwrap();
    fs::write(music.join("song"), b"song").unwrap();
    transfer.redo();
    assert_eq!(fs::read(music.join("song")).unwrap(), b"song");
    // Undone all the same, and told.
    let undone = crate::commands::ops::undo_last_action_report(&transfer.history);
    let report = transfer.runtime.block_on(undone).unwrap();
    assert_eq!(report.links_left, std::slice::from_ref(&music));
    assert_eq!(fs::read(music.join("song")).unwrap(), b"song");
    assert_eq!(names(&source), ["My Music", "b.txt"]);
    transfer.redo();
    assert_eq!(names(&source), ["My Music"]);
}
