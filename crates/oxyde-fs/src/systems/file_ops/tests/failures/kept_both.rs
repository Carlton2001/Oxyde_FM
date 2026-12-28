//! What « keep both » becomes when some files are left out, then asked for again.
use super::*;
use crate::models::ConflictAction;

/// `operation` with `decided` about items below the folder of the sources.
fn deciding(album: &Album, kind: FileOpType, decided: &[(&str, ConflictAction)]) -> FileOperation {
    let mut operation = album.operation(kind);
    let decided = decided.iter().map(|(name, action)| {
        let path = name
            .split('/')
            .fold(album.root.path().to_path_buf(), |path, name| {
                path.join(name)
            });
        (path.to_string_lossy().into_owned(), *action)
    });
    operation.resolutions = Some(decided.collect());
    operation
}

#[test]
fn a_retry_fills_the_folder_that_was_kept_with_the_other() {
    if reads_all() {
        return;
    }
    let album = Album::here();
    fs::create_dir(album.target.path().join("album")).unwrap();
    fs::write(album.copied("1.jpg"), "mine").unwrap();
    let path = album.path("1.jpg");
    let refused = Refused::file(&path);
    let kept = [("album", ConflictAction::KeepBoth)];
    let first = run(deciding(&album, FileOpType::Copy, &kept), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(first.left().failed, 1);
    let second = album.target.path().join("album (2)");
    assert!(second.join("sub/a.jpg").exists() && !second.join("1.jpg").exists());

    drop(refused);
    // Somebody put another file there in the meantime.
    fs::write(second.join("1.jpg"), "late").unwrap();
    let again = run(first.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(again.operation.status, OpStatus::Completed);
    let read = |path: PathBuf| fs::read(path).unwrap();
    assert_eq!(read(second.join("1 (2).jpg")), [1; 5000]);
    assert_eq!(read(second.join("1.jpg")), b"late");
    assert_eq!(read(album.copied("1.jpg")), b"mine");
    assert_eq!(content(album.target.path()).len(), 18);
    undo(&again);
    assert!(!second.join("1 (2).jpg").exists());
}

#[test]
fn a_file_left_out_is_kept_with_the_other_once_it_can_be_read() {
    let Some(target) = elsewhere().filter(|_| !reads_all()) else {
        return;
    };
    let album = Album::new(target);
    fs::create_dir(album.target.path().join("album")).unwrap();
    fs::write(album.copied("1.jpg"), "mine").unwrap();
    let path = album.path("1.jpg");
    let refused = Refused::file(&path);
    let decided = [
        ("album", ConflictAction::Replace),
        ("album/1.jpg", ConflictAction::KeepBoth),
    ];
    let first = run(deciding(&album, FileOpType::Move, &decided), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(first.left().failed, 1);
    assert!(path.exists() && !album.copied("1 (2).jpg").exists());

    drop(refused);
    let again = run(first.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(again.operation.status, OpStatus::Completed);
    assert!(!path.exists());
    assert_eq!(fs::read(album.copied("1 (2).jpg")).unwrap(), [1; 5000]);
    assert_eq!(fs::read(album.copied("1.jpg")).unwrap(), b"mine");
}

#[test]
fn a_retry_keeps_the_file_that_came_since_even_in_a_folder_that_merges() {
    let Some(target) = elsewhere().filter(|_| !reads_all()) else {
        return;
    };
    let album = Album::new(target);
    fs::create_dir(album.target.path().join("album")).unwrap();
    fs::write(album.copied("2.jpg"), "mine").unwrap();
    let paths = ["1.jpg", "2.jpg"].map(|name| album.path(name));
    let refused = paths.each_ref().map(|path| Refused::file(path));
    let decided = [
        ("album", ConflictAction::Replace),
        ("album/2.jpg", ConflictAction::Replace),
    ];
    let first = run(deciding(&album, FileOpType::Move, &decided), |_| {
        Some(FailureAnswer::Skip)
    });
    assert_eq!(first.left().failed, 2);

    drop(refused);
    fs::write(album.copied("1.jpg"), "late").unwrap();
    let again = run(first.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(again.operation.status, OpStatus::Completed);
    // Nobody was asked about the first, and the user agreed to replace the second.
    assert_eq!(fs::read(album.copied("1.jpg")).unwrap(), b"late");
    assert!(paths[0].exists());
    assert_eq!(fs::read(album.copied("2.jpg")).unwrap(), [2; 5000]);
    assert!(!paths[1].exists());
}

/// Numbered for having the name of another source, the item left out keeps its place.
#[test]
fn a_retry_numbers_again_the_second_source_of_a_name() {
    if reads_all() {
        return;
    }
    let (root, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let sources = ["1", "2"].map(|folder| root.path().join(folder).join("a.txt"));
    for (source, content) in sources.iter().zip(["one", "two"]) {
        fs::create_dir(source.parent().unwrap()).unwrap();
        fs::write(source, content).unwrap();
    }
    let refused = Refused::file(&sources[1]);
    let to = Some(target.path().to_path_buf());
    let operation = FileOperation::new(FileOpType::Copy, sources.to_vec(), to, None);
    let first = run(operation, |_| Some(FailureAnswer::Skip));
    assert_eq!(first.left().failed, 1);
    drop(refused);
    let again = run(first.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(again.operation.status, OpStatus::Completed);
    let read = |name: &str| fs::read(target.path().join(name)).unwrap();
    assert_eq!(
        (read("a.txt"), read("a (2).txt")),
        (b"one".into(), b"two".into())
    );
}

/// Its folder takes another name than the plan gave it: what was left out below follows.
#[cfg(unix)]
#[test]
fn a_folder_left_out_goes_where_the_one_that_holds_it_went() {
    use crate::systems::given_names::latecomer;
    if reads_all() {
        return;
    }
    let album = Album::here();
    fs::create_dir(album.target.path().join("album")).unwrap();
    set_mode(&album.path("sub"), 0);
    latecomer::comes(album.target.path(), 1, true);
    let kept = [("album", ConflictAction::KeepBoth)];
    let first = run(deciding(&album, FileOpType::Copy, &kept), |_| {
        Some(FailureAnswer::Skip)
    });
    set_mode(&album.path("sub"), 0o755);
    assert_eq!(first.names(), ["sub"]);
    let again = run(first.operation.left_out_retry().unwrap(), |_| None);
    assert_eq!(again.operation.status, OpStatus::Completed);
    let place = |name: &str| album.target.path().join(name);
    assert!(place("album (3)/1.jpg").exists());
    assert_eq!(fs::read(place("album (3)/sub/a.jpg")).unwrap(), b"a");
    assert_eq!(fs::read_dir(place("album (2)")).unwrap().count(), 0);
}
