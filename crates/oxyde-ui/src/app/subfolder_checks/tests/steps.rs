use super::*;
use oxyde_platform_api::models::file_entry::FileStamp;
use std::time::SystemTime;

const COMPLETE_COST: Duration = Duration::from_millis(200);

fn entry(name: &str, is_dir: bool) -> FileEntry {
    FileEntry {
        path: name.into(),
        is_dir,
        ..Default::default()
    }
}

fn dated(name: &str, seconds: u64) -> FileEntry {
    let mut entry = entry(name, true);
    entry.created = Some(1);
    entry.content_stamp = Some(FileStamp {
        length: 0,
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
    });
    entry
}

fn names(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// What a partial check of `files` knows once `before` was checked.
fn after(before: &[FileEntry], named: &[&str], denied: &[&str]) -> Earlier {
    Earlier {
        asked: Arc::new(Questions::of(before, None).asked),
        named: Arc::new(names(named)),
        denied: Arc::new(names(denied)),
    }
}

fn checked(now: Instant) -> SubfolderChecks {
    let mut checks = SubfolderChecks::default();
    assert_eq!(checks.step(now), Step::Complete);
    checks.start(true);
    checks.finish(Some(Asked::default()), Some(COMPLETE_COST), now);
    checks
}

#[::core::prelude::v1::test]
fn a_complete_check_asks_about_every_folder_and_no_file() {
    let files = [dated("a", 1), entry("note.txt", false), dated("b", 1)];
    let questions = Questions::of(&files, None);
    assert_eq!(questions.subfolders, ["a", "b"]);
    assert!(questions.denied.is_empty());
}

#[::core::prelude::v1::test]
fn a_partial_check_asks_about_what_is_new_or_seems_changed() {
    let before = [dated("kept", 1), dated("changed", 1), dated("named", 1)];
    let earlier = after(&before, &["named", "note.txt"], &[]);
    let files = [
        dated("kept", 1),
        dated("changed", 2),
        dated("named", 1),
        dated("new", 1),
    ];
    let questions = Questions::of(&files, Some(&earlier));
    assert_eq!(questions.subfolders, ["changed", "named", "new"]);
    // All of them have been asked once these have answered.
    let earlier = Earlier {
        asked: Arc::new(questions.asked),
        named: Default::default(),
        denied: Default::default(),
    };
    assert!(Questions::of(&files, Some(&earlier)).subfolders.is_empty());
}

#[::core::prelude::v1::test]
fn new_permissions_or_another_folder_of_the_same_name_are_asked_again() {
    let before = [dated("mode", 1), dated("copy", 1), dated("link", 1)];
    let mut files = before.clone();
    files[0].mode = Some(0o500);
    files[1].created = Some(2);
    files[2].is_symlink = true;
    let questions = Questions::of(&files, Some(&after(&before, &[], &[])));
    assert_eq!(questions.subfolders, ["mode", "copy", "link"]);
}

#[::core::prelude::v1::test]
fn a_folder_removed_then_created_again_is_asked_again() {
    let before = [dated("kept", 1), dated("back", 1)];
    let gone = Questions::of(&before[..1], Some(&after(&before, &[], &[])));
    assert!(gone.subfolders.is_empty());
    let earlier = Earlier {
        asked: Arc::new(gone.asked),
        named: Default::default(),
        denied: Default::default(),
    };
    // Even listed with the date it had.
    assert_eq!(Questions::of(&before, Some(&earlier)).subfolders, ["back"]);
}

#[::core::prelude::v1::test]
fn refusals_stay_only_for_the_folders_listed_and_not_asked_again() {
    let before = [dated("kept", 1), dated("changed", 1), dated("gone", 1)];
    let earlier = after(&before, &[], &["kept", "changed", "gone"]);
    let files = [dated("kept", 1), dated("changed", 2)];
    let questions = Questions::of(&files, Some(&earlier));
    assert_eq!(questions.denied, names(&["kept"]));
    assert_eq!(questions.subfolders, ["changed"]);
}

#[::core::prelude::v1::test]
fn complete_checks_are_spaced_by_what_they_cost() {
    let start = Instant::now();
    let mut checks = checked(start);
    assert_eq!(checks.step(start + SPACING / 2), Step::Partial);
    assert_eq!(checks.step(start + SPACING), Step::Complete);
    // A slow share waits longer.
    checks.start(true);
    let took = Duration::from_secs(3);
    checks.finish(Some(Asked::default()), Some(took), start);
    assert_eq!(checks.step(start + SPACING), Step::Partial);
    assert_eq!(checks.step(start + took * COST_FACTOR), Step::Complete);
    // One that stopped answering is not left with wrong arrows for long.
    checks.start(true);
    checks.finish(Some(Asked::default()), Some(MAX_SPACING * 3), start);
    assert_eq!(checks.step(start + MAX_SPACING / 2), Step::Partial);
    assert_eq!(checks.step(start + MAX_SPACING), Step::Complete);
}

#[::core::prelude::v1::test]
fn a_partial_check_does_not_put_off_the_complete_one() {
    let start = Instant::now();
    let mut checks = checked(start);
    let next = checks.next_complete();
    checks.due = Some(Arc::new(Task::ready(())));
    checks.start(false);
    checks.finish(Some(Asked::default()), None, start + SPACING / 2);
    assert_eq!(checks.next_complete(), next);
    // The timer goes with the complete check: nothing waits once the folder is calm.
    assert!(checks.due.is_some());
    checks.start(true);
    assert!(checks.due.is_none());
}

#[::core::prelude::v1::test]
fn a_demanded_check_neither_waits_nor_lets_the_one_in_progress_answer() {
    let start = Instant::now();
    let mut checks = checked(start);
    let stop = checks.start(false);
    assert_eq!(checks.step(start), Step::Later);
    assert!(checks.awaits(&stop));
    checks.demand();
    assert_eq!(checks.step(start), Step::Complete);
    let newer = checks.start(true);
    assert!(stop.load(Ordering::Relaxed));
    assert!(!checks.awaits(&stop));
    assert!(checks.awaits(&newer) && !newer.load(Ordering::Relaxed));
}

#[::core::prelude::v1::test]
fn a_folder_listed_again_during_a_check_is_checked_after_it() {
    let start = Instant::now();
    let mut checks = checked(start);
    checks.start(false);
    checks.name(&names(&["a"]));
    checks.again = true;
    assert!(checks.finish(Some(Asked::default()), None, start));
    // What the watcher named meanwhile is for that next check.
    assert_eq!(*checks.named, names(&["a"]));
    checks.start(false);
    assert!(checks.named.is_empty());
    assert!(!checks.finish(Some(Asked::default()), None, start));
}

#[::core::prelude::v1::test]
fn a_failed_check_leaves_everything_to_ask() {
    let start = Instant::now();
    let mut checks = checked(start);
    checks.start(false);
    checks.finish(None, None, start);
    assert_eq!(checks.step(start), Step::Complete);
}

#[::core::prelude::v1::test]
fn a_drive_that_came_back_is_asked_everything_again() {
    let start = Instant::now();
    let mut checks = checked(start);
    checks.folder = "folder".into();
    checks.due = Some(Arc::new(Task::ready(())));
    let stop = checks.start(false);
    checks.restart();
    assert!(stop.load(Ordering::Relaxed) && checks.due.is_none());
    assert_eq!(checks.step(start), Step::Complete);
    // The answers of the tab stay for the folder it is still in.
    assert_eq!(checks.folder, "folder");
}

#[::core::prelude::v1::test]
fn arrows_that_change_nothing_leave_the_shared_map_alone() {
    let mut shown = Arc::new(HashMap::from([("a".to_string(), true)]));
    let frame = shown.clone();
    let arrows = |a, b| vec![("a".to_string(), a), ("b".to_string(), b)];
    assert!(!show_arrows(&mut shown, arrows(true, false)));
    assert!(Arc::ptr_eq(&shown, &frame) && shown.len() == 1);
    assert!(show_arrows(&mut shown, arrows(false, true)));
    assert_eq!(*shown, HashMap::from([("b".to_string(), true)]));
}

#[::core::prelude::v1::test]
fn a_tab_leaving_its_folder_drops_its_answers_and_stops_its_check() {
    let mut tab = TabState::new("tab".into(), "folder".into());
    let stop = tab.subfolder_checks.start(true);
    tab.denied_subfolders = Arc::new(names(&["a"]));
    // A copy, as a move to another pane may make, still waits for the answers.
    let copy = tab.clone();
    tab.clear_files();
    assert!(tab.denied_subfolders.is_empty());
    assert!(!tab.subfolder_checks.awaits(&stop));
    assert!(copy.subfolder_checks.awaits(&stop) && !stop.load(Ordering::Relaxed));
    drop(copy);
    assert!(stop.load(Ordering::Relaxed));
}
