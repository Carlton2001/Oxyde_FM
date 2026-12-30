use super::*;
use crate::commands::ops::{redo_last_action, undo_last_action};
use crate::models::{CommandError, HistoryManager};
use std::fs;

fn names(list: &[&str]) -> impl Iterator<Item = OsString> {
    let list: Vec<OsString> = list.iter().map(OsString::from).collect();
    list.into_iter()
}

/// A folder holding `a.txt` and an empty `into`.
fn place() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("a.txt");
    fs::write(&target, b"contents").unwrap();
    let folder = root.path().join("into");
    fs::create_dir(&folder).unwrap();
    (root, target, folder)
}

fn link(target: &Path, folder: &Path, name: &str) -> NewLink {
    create(target, folder, &mut names(&[name]), None).unwrap()
}

fn gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err()
}

/// Another program's change to the item: the link leads elsewhere, the shortcut holds more.
fn change(path: &Path) {
    #[cfg(unix)]
    {
        fs::remove_file(path).unwrap();
        std::os::unix::fs::symlink("/elsewhere", path).unwrap();
    }
    #[cfg(windows)]
    {
        let mut bytes = fs::read(path).unwrap();
        bytes.push(0);
        fs::write(path, bytes).unwrap();
    }
}

fn issue(error: CommandError) -> Issue {
    match error {
        CommandError::LinkHistory(failure) => failure.issue,
        other => panic!("{other}"),
    }
}

#[test]
fn a_link_takes_the_first_free_name_and_undo_and_redo_follow_it() {
    let (_root, target, folder) = place();
    fs::write(folder.join("one"), b"taken").unwrap();
    fs::create_dir(folder.join("two")).unwrap();

    let made = create(&target, &folder, &mut names(&["one", "two", "three"]), None).unwrap();

    assert_eq!(made.path, folder.join("three"));
    assert_eq!(fs::read(folder.join("one")).unwrap(), b"taken");
    #[cfg(unix)]
    assert_eq!(fs::read_link(&made.path).unwrap(), target);
    let history = HistoryManager::new();
    history.push(transaction(vec![made.clone()]));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(undo_last_action(&history)).unwrap();
    assert!(gone(&made.path));
    assert_eq!(fs::read(&target).unwrap(), b"contents");
    runtime.block_on(redo_last_action(&history)).unwrap();
    assert!(!gone(&made.path));
    // The item created again is the one the next Undo removes.
    runtime.block_on(undo_last_action(&history)).unwrap();
    assert!(gone(&made.path));
}

#[cfg(unix)]
#[test]
fn a_link_to_a_link_names_the_link_and_a_name_that_is_not_text_is_kept() {
    use std::os::unix::ffi::OsStrExt;
    let (root, target, folder) = place();
    let first = root.path().join("first");
    std::os::unix::fs::symlink(&target, &first).unwrap();
    assert_eq!(
        fs::read_link(link(&first, &folder, "second").path).unwrap(),
        first
    );
    let raw = root.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    fs::write(&raw, b"x").unwrap();
    assert_eq!(
        fs::read_link(link(&raw, &folder, "third").path).unwrap(),
        raw
    );
}

#[test]
fn undo_leaves_an_item_changed_since_and_keeps_only_it_in_the_entry() {
    let (_root, target, folder) = place();
    let links = vec![
        link(&target, &folder, "kept"),
        link(&target, &folder, "removed"),
    ];
    change(&folder.join("kept"));

    let history = HistoryManager::new();
    history.push(transaction(links));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let error = runtime.block_on(undo_last_action(&history)).unwrap_err();

    assert_eq!(issue(error), Issue::Changed);
    assert!(!gone(&folder.join("kept")));
    assert!(gone(&folder.join("removed")));
    let left = history.get_state().undo_stack;
    let left = &left.last().unwrap().details.new_links;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].path, folder.join("kept"));
}

#[test]
fn undo_of_a_link_deleted_since_gives_way_to_the_action_before() {
    let (_root, target, folder) = place();
    let made = link(&target, &folder, "gone");
    let older = link(&target, &folder, "older");
    let history = HistoryManager::new();
    history.push(transaction(vec![older.clone()]));
    history.push(transaction(vec![made.clone()]));
    fs::remove_file(&made.path).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(undo_last_action(&history)).unwrap();
    assert!(!gone(&older.path));
    runtime.block_on(undo_last_action(&history)).unwrap();
    assert!(gone(&older.path));
    // Undo took nothing away from the other: Redo has it only.
    runtime.block_on(redo_last_action(&history)).unwrap();
    assert!(!gone(&older.path) && gone(&made.path));
    assert!(history.get_state().redo_stack.is_empty());
}

/// Without an identity, nothing tells that it is not on a volume out of reach.
#[test]
fn undo_tells_of_a_link_that_may_be_out_of_reach() {
    let (_root, target, folder) = place();
    let made = link(&target, &folder, "gone");
    fs::remove_file(&made.path).unwrap();
    let made = NewLink {
        identity: None,
        ..made
    };
    let (left, error) = undo(&[made], None).unwrap_err();
    assert_eq!(left.len(), 1);
    assert_eq!(issue(plain(error).into()), Issue::Missing);
}

#[test]
fn redo_creates_nothing_once_one_name_is_taken() {
    let (_root, target, folder) = place();
    let links = vec![
        link(&target, &folder, "free"),
        link(&target, &folder, "taken"),
    ];
    undo(&links, None).unwrap();
    fs::write(folder.join("taken"), b"another").unwrap();

    let mut entry = details(links);
    let error = redo(&mut entry, None).unwrap_err();

    assert_eq!(issue(plain(error).into()), Issue::Conflict);
    assert!(gone(&folder.join("free")));
    assert_eq!(fs::read(folder.join("taken")).unwrap(), b"another");
}

#[test]
fn a_protected_folder_takes_its_link_through_an_administrator() {
    use crate::closed_folder::{everywhere_at_home, Closed, Side as StandIn};
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let administrator = StandIn::new(&closed);
    let reach = |_: ProtectedChange<'_>| true;
    let side: Side<'_> = Some((&administrator, &reach));
    let target = closed.root.path().join("a.txt");
    fs::write(&target, b"x").unwrap();
    let folder = closed.folder();
    assert!(create(&target, &folder, &mut names(&["made"]), None).is_err());

    let made = create(&target, &folder, &mut names(&["made"]), side).unwrap();

    assert_eq!(closed.names(), ["made"]);
    assert!(undo(std::slice::from_ref(&made), side).is_ok());
    assert!(closed.names().is_empty());
    let mut entry = details(vec![made]);
    assert!(redo(&mut entry, side).is_ok());
    assert_eq!(closed.names(), ["made"]);
}

#[test]
fn a_link_already_deleted_does_not_keep_undo_from_removing_the_others() {
    let (_root, target, folder) = place();
    let links = vec![
        link(&target, &folder, "deleted"),
        link(&target, &folder, "left"),
    ];
    fs::remove_file(folder.join("deleted")).unwrap();
    let history = HistoryManager::new();
    history.push(transaction(links));
    let runtime = tokio::runtime::Runtime::new().unwrap();

    runtime.block_on(undo_last_action(&history)).unwrap();

    assert!(gone(&folder.join("left")));
    // Redo makes again all the action had made.
    runtime.block_on(redo_last_action(&history)).unwrap();
    assert!(!gone(&folder.join("left")));
    assert!(!gone(&folder.join("deleted")));
}

/// Three links in a closed folder.
fn protected_links(closed: &std::sync::Arc<crate::closed_folder::Closed>) -> Vec<NewLink> {
    let reach = |_: ProtectedChange<'_>| true;
    let target = closed.root.path().join("a.txt");
    fs::write(&target, b"x").unwrap();
    let maker = crate::closed_folder::Side::new(closed);
    let made = ["one", "two", "three"].map(|name| {
        let side: Side<'_> = Some((&maker, &reach));
        create(&target, &closed.folder(), &mut names(&[name]), side).unwrap()
    });
    made.into()
}

#[test]
fn undo_stops_with_its_administrator_and_not_for_one_refusal() {
    use crate::closed_folder::{everywhere_at_home, Closed, Side as StandIn};
    use std::sync::atomic::{AtomicUsize, Ordering};
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let links = protected_links(&closed);
    let reach = |_: ProtectedChange<'_>| true;
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let gone = StandIn::new(&closed).with(move |_| {
        seen.fetch_add(1, Ordering::Relaxed);
        Some(AdministratorError::Unavailable("no agent".into()))
    });
    let (left, error) = undo(&links, Some((&gone, &reach))).unwrap_err();
    assert!(matches!(error, AdministratorError::Unavailable(_)));
    let paths = |links: &[NewLink]| links.iter().map(|it| it.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&left), paths(&links));
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let refusing = StandIn::new(&closed).with(|path| {
        let refused = || AdministratorError::Refused("a file of the system".into());
        path.ends_with("two").then(refused)
    });
    let (left, _) = undo(&links, Some((&refusing, &reach))).unwrap_err();
    assert_eq!(paths(&left), paths(&links[1..2]));
    assert_eq!(closed.names(), ["two"]);
}

#[test]
fn a_redo_that_loses_its_administrator_asks_nothing_more() {
    use crate::closed_folder::{everywhere_at_home, Closed, Side as StandIn};
    use std::sync::atomic::{AtomicUsize, Ordering};
    if everywhere_at_home() {
        return;
    }
    let closed = Closed::new();
    let links = protected_links(&closed);
    let reach = |_: ProtectedChange<'_>| true;
    let side = StandIn::new(&closed);
    assert!(undo(&links, Some((&side, &reach))).is_ok());
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let gone = StandIn::new(&closed).with(move |_| {
        let before = seen.fetch_add(1, Ordering::Relaxed);
        (before >= 2).then(|| AdministratorError::Unavailable("no agent".into()))
    });
    // The two links made stay: the folder is to be checked.
    let error = redo(&mut details(links), Some((&gone, &reach))).unwrap_err();
    assert!(matches!(error, AdministratorError::Lost(_)), "{error}");
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(closed.names(), ["one", "two"]);
}

#[test]
fn a_failed_redo_takes_back_its_links_while_the_administrator_answers() {
    use crate::closed_folder::{everywhere_at_home, Closed, Side as StandIn};
    use std::sync::atomic::{AtomicUsize, Ordering};
    if everywhere_at_home() {
        return;
    }
    // Whether the administrator then refuses to remove "one".
    for refused in [false, true] {
        let closed = Closed::new();
        let links = protected_links(&closed);
        let reach = |_: ProtectedChange<'_>| true;
        let side = StandIn::new(&closed);
        assert!(undo(&links, Some((&side, &reach))).is_ok());
        let calls = AtomicUsize::new(0);
        let unnamed =
            StandIn::new(&closed).with(move |path| match calls.fetch_add(1, Ordering::Relaxed) {
                2 => Some(AdministratorError::Unnamed(path.display().to_string())),
                4 if refused => Some(AdministratorError::Refused("5".into())),
                _ => None,
            });
        let error = redo(&mut details(links), Some((&unnamed, &reach))).unwrap_err();
        if refused {
            assert!(matches!(error, AdministratorError::Lost(_)), "{error}");
            assert_eq!(closed.names(), ["one"]);
        } else {
            assert!(matches!(error, AdministratorError::Unnamed(_)), "{error}");
            assert!(closed.names().is_empty());
        }
    }
}
