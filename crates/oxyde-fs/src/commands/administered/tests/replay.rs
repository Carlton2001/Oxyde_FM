//! A folder closed to the user, and an administrator that opens it for the time of a change.
use super::*;
use crate::closed_folder::{everywhere_at_home, Closed, Side};
use crate::commands::ops::{redo_last_action, undo_last_action};
use crate::models::Transaction;
use std::fs;

/// Whether Oxyde would ask here: not in a session already elevated.
#[cfg(target_os = "windows")]
fn would_ask() -> bool {
    platform().administrator_reach(ProtectedChange::AddFile {
        folder: Path::new(r"C:\Windows"),
    })
}

fn names(name: &str) -> impl Iterator<Item = String> {
    let name = name.to_owned();
    (1..).map(move |number| match number {
        1 => name.clone(),
        number => format!("{name} {number}"),
    })
}

fn now<R>(future: impl std::future::Future<Output = R>) -> R {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn created(history: &HistoryManager, side: &Side) -> PathBuf {
    let (path, identity) =
        create_folder(side, &side.closed.folder(), &mut names("Folder")).unwrap();
    history.push(Transaction::new(
        TransactionType::NewFolder,
        TransactionDetails {
            paths: vec![path.to_string_lossy().into_owned()],
            new_folder_identity: Some(identity.unwrap()),
            ..Default::default()
        },
    ));
    path
}

fn next(history: &HistoryManager, replay: Replay) -> String {
    let operation = replay.begin(history).unwrap().unwrap();
    operation.transaction().id.clone()
}

#[test]
fn a_new_folder_is_undone_and_made_again() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    let path = created(&history, &side);
    assert_eq!(closed.names(), ["Folder"]);
    // The user's rights are refused, and the entry waits.
    now(undo_last_action(&history)).unwrap_err();
    assert_eq!(closed.names(), ["Folder"]);
    replay(&history, &next(&history, Replay::Undo), Replay::Undo, &side).unwrap();
    assert!(closed.names().is_empty());
    now(redo_last_action(&history)).unwrap_err();
    replay(&history, &next(&history, Replay::Redo), Replay::Redo, &side).unwrap();
    assert!(path.is_dir());
    // The folder made again is the one the next Undo knows.
    replay(&history, &next(&history, Replay::Undo), Replay::Undo, &side).unwrap();
    assert!(closed.names().is_empty());
}

#[test]
fn a_rename_is_undone_and_made_again_on_the_same_item() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    let template = closed.root.path().join("template");
    fs::write(&template, b"contents").unwrap();
    let old = create_file(
        &side,
        &closed.folder(),
        Some(&template),
        &mut names("old.txt"),
    )
    .unwrap();
    let new = closed.folder().join("new.txt");
    let proof = rename(&side, &old, &new, None).unwrap().unwrap();
    crate::commands::io::record_captured_rename(
        &history,
        &old.to_string_lossy(),
        &new.to_string_lossy(),
        proof,
    );
    now(undo_last_action(&history)).unwrap_err();
    replay(&history, &next(&history, Replay::Undo), Replay::Undo, &side).unwrap();
    assert_eq!(closed.names(), ["old.txt"]);
    replay(&history, &next(&history, Replay::Redo), Replay::Redo, &side).unwrap();
    assert_eq!(closed.names(), ["new.txt"]);
    assert_eq!(fs::read(&new).unwrap(), b"contents");
    // Another file under that name is not the one renamed.
    closed.opened(|| {
        fs::rename(&new, closed.folder().join("elsewhere")).unwrap();
        fs::write(&new, b"another").unwrap();
    });
    let changes = side.changes();
    let id = next(&history, Replay::Undo);
    let error = replay(&history, &id, Replay::Undo, &side).unwrap_err();
    assert!(matches!(
        &error,
        AdministratorError::Failed(error)
            if error.get_ref().is_some_and(|error| error.is::<HistoryRenameFailure>())
    ));
    assert_eq!(side.changes(), changes);
    assert_eq!(fs::read(&new).unwrap(), b"another");
    // The entry waits for the file to be back.
    assert_eq!(next(&history, Replay::Undo), id);
}

#[test]
fn a_folder_that_took_something_is_not_undone() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    let path = created(&history, &side);
    closed.opened(|| fs::write(path.join("inside"), b"kept").unwrap());
    let changes = side.changes();
    let id = next(&history, Replay::Undo);
    let error = replay(&history, &id, Replay::Undo, &side).unwrap_err();
    assert!(matches!(
        CommandError::from(match error {
            AdministratorError::Failed(error) => error,
            error => panic!("{error:?}"),
        }),
        CommandError::NewFolderHistory(failure)
            if failure.issue == NewFolderHistoryIssue::NotEmpty
    ));
    assert_eq!(side.changes(), changes);
    assert_eq!(fs::read(path.join("inside")).unwrap(), b"kept");
}

#[test]
fn a_name_taken_meanwhile_is_kept_and_the_change_taken_back() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let old = create_file(&side, &closed.folder(), None, &mut names("old")).unwrap();
    let new = closed.folder().join("new");
    *side.rival.lock().unwrap() = Some("new");
    let error = rename(&side, &old, &new, None).unwrap_err();
    assert!(matches!(
        error,
        AdministratorError::Failed(error) if error.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(closed.names(), ["new", "old"]);
    assert_eq!(fs::read(&new).unwrap(), b"rival");
    // A name already there costs no change.
    let changes = side.changes();
    rename(&side, &old, &new, None).unwrap_err();
    assert_eq!(side.changes(), changes);

    let history = HistoryManager::new();
    created(&history, &side);
    replay(&history, &next(&history, Replay::Undo), Replay::Undo, &side).unwrap();
    *side.rival.lock().unwrap() = Some("Folder");
    let id = next(&history, Replay::Redo);
    replay(&history, &id, Replay::Redo, &side).unwrap_err();
    assert_eq!(closed.names(), ["Folder", "new", "old"]);
    assert_eq!(next(&history, Replay::Redo), id);
}

#[test]
fn only_the_entry_asked_about_is_replayed() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    created(&history, &side);
    let asked = next(&history, Replay::Undo);
    created(&history, &side);
    assert_eq!(closed.names(), ["Folder", "Folder 2"]);
    replay(&history, &asked, Replay::Undo, &side).unwrap_err();
    assert_eq!(closed.names(), ["Folder", "Folder 2"]);
    assert_ne!(next(&history, Replay::Undo), asked);
}

#[cfg(target_os = "windows")]
#[test]
fn nothing_is_asked_for_a_change_that_would_be_refused_or_needs_no_one() {
    if everywhere_at_home() || !would_ask() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    let path = created(&history, &side);
    let entry = replayable(&history, Replay::Undo).unwrap().unwrap();
    assert_eq!(entry.id, next(&history, Replay::Undo));
    assert_eq!(
        (entry.kind, &entry.item),
        (TransactionType::NewFolder, &path)
    );
    assert_eq!(replayable(&history, Replay::Redo).unwrap(), None);
    closed.set(false);
    assert_eq!(replayable(&history, Replay::Undo).unwrap(), None);
    fs::write(path.join("inside"), b"").unwrap();
    closed.set(true);
    assert!(matches!(
        replayable(&history, Replay::Undo),
        Err(CommandError::NewFolderHistory(failure))
            if failure.issue == NewFolderHistoryIssue::NotEmpty
    ));
}

#[cfg(target_os = "windows")]
#[test]
fn a_name_changed_in_case_alone_is_renamed() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let old = create_file(&side, &closed.folder(), None, &mut names("name")).unwrap();
    rename(&side, &old, &closed.folder().join("NAME"), None)
        .unwrap()
        .unwrap();
    assert_eq!(closed.names(), ["NAME"]);
}

#[cfg(target_os = "windows")]
#[test]
fn nothing_is_asked_for_a_name_already_taken() {
    if everywhere_at_home() || !would_ask() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let create = |name| create_file(&side, &closed.folder(), None, &mut names(name)).unwrap();
    let (old, taken) = (create("old"), create("taken"));
    let free = closed.folder().join("free");
    assert!(renamable(&old, &free).unwrap());
    let error = renamable(&old, &taken).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
    closed.set(false);
    assert!(!renamable(&old, &free).unwrap());
}

/// Linux names to root only folders whose every parent is the system's alone.
#[cfg(target_os = "windows")]
#[test]
fn no_folder_above_takes_another_place_during_a_removal() {
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let side = Side::new(&closed);
    let history = HistoryManager::new();
    created(&history, &side);
    replay(&history, &next(&history, Replay::Undo), Replay::Undo, &side).unwrap();
    assert!(!side.moved.load(std::sync::atomic::Ordering::Relaxed));
    assert!(closed.names().is_empty());
}

#[cfg(target_os = "windows")]
#[test]
fn nothing_is_asked_for_a_name_in_an_archive() {
    if everywhere_at_home() || !would_ask() {
        return;
    }
    let closed = Closed::new();
    let archive = closed.folder().join("archive.zip");
    let outside = closed.root.path().join("archive.zip");
    fs::write(&outside, b"PK\x05\x06").unwrap();
    // As the files of a protected folder are.
    let _rights = crate::platform::windows_closed_folder_tests::ClosedFolder::new(&outside);
    closed.opened(|| fs::rename(&outside, &archive).unwrap());
    let renamed = renamable(&archive.join("old"), &archive.join("new"));
    assert!(!renamed.unwrap());
}

/// The user's folder `way` leads to `leads`, instead of where it led.
fn lead(way: &Path, leads: &Path) {
    #[cfg(windows)]
    {
        let _ = fs::remove_dir(way);
        crate::platform::windows_reparse_tests::junction(way, leads);
    }
    #[cfg(unix)]
    {
        let _ = fs::remove_file(way);
        std::os::unix::fs::symlink(leads, way).unwrap();
    }
}

#[test]
fn a_place_is_the_folder_its_path_led_to() {
    let root = tempfile::tempdir().unwrap();
    let [first, second, way] = ["first", "second", "way"].map(|name| root.path().join(name));
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    lead(&way, &first);
    let place = Place::new(&way).unwrap();
    assert!(place.is_that_of(&Place::new(&first).unwrap()));
    // Held, it takes changes all the same.
    let held = place.held().unwrap();
    fs::write(way.join("made"), "").unwrap();
    fs::rename(way.join("made"), way.join("named")).unwrap();
    drop(held);
    lead(&way, &second);
    assert!(!place.is_that_of(&Place::new(&way).unwrap()));
    let error = place.held().err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

/// What an Undo takes away is known by its proof, not by where it is.
#[test]
fn a_redo_goes_where_it_was_asked_about() {
    let root = tempfile::tempdir().unwrap();
    let [first, second, way] = ["first", "second", "way"].map(|name| root.path().join(name));
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    lead(&way, &first);
    let details = TransactionDetails {
        paths: ["a", "b"]
            .map(|name| path_text::encode(&way.join(name)))
            .into(),
        ..Default::default()
    };
    let transaction = Transaction::new(TransactionType::NewLink, details);
    assert!(places(&transaction, Replay::Undo).is_empty());
    let entry = AdministeredEntry {
        id: transaction.id.clone(),
        kind: transaction.op_type,
        item: way.join("a"),
        places: places(&transaction, Replay::Redo),
    };
    assert_eq!(entry.places.len(), 1);
    entry.check_places().unwrap();
    lead(&way, &second);
    entry.check_places().unwrap_err();
}
