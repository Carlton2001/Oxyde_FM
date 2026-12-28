//! The links Windows keeps for old programs, as `My Music` in Documents: they never ask, and
//! only leave a folder with it.
use super::*;

/// A folder as Documents, holding `names` and `My Music`, which leads to `leads`.
fn documents(folder: &Path, names: &[&str], leads: &Path) {
    fs::create_dir_all(folder).unwrap();
    for name in names {
        fs::write(folder.join(name), name).unwrap();
    }
    let plain = folder.with_extension("junction");
    junction(&plain, leads);
    compatibility_link(&folder.join("My Music"), &plain);
    fs::remove_dir(plain).unwrap();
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
    let root = tempfile::tempdir().unwrap();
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
        let root = tempfile::tempdir().unwrap();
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
    let root = tempfile::tempdir().unwrap();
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

/// Without elevation, no program creates one on the share of its own computer.
#[::core::prelude::v1::test]
fn ones_leave_for_a_share_with_their_folder() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().to_str().unwrap().replacen(":\\", "$\\", 1);
    let share = PathBuf::from(format!(r"\\localhost\{local}"));
    if share.read_dir().is_ok() {
        refused_by(&share);
    }
}

/// Moves to `target`, where links may not exist, a folder that empties and one that keeps a
/// file.
fn refused_by(target: &Path) {
    let root = tempfile::tempdir().unwrap();
    let (whole, partial) = (root.path().join("whole"), root.path().join("partial"));
    documents(&whole, &["a.txt"], root.path());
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
    transfer.undo();
    assert_eq!(fs::read(whole.join("a.txt")).unwrap(), b"a.txt");
    assert_eq!(names(&partial), ["My Music", "a.txt", "b.txt"]);
}
