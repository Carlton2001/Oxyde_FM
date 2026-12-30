//! Their Undo, by an administrator too.
use super::*;
use crate::commands::administered::{replay_in, Replay};
use crate::models::error::{
    HistoryCopyFailure, HistoryCopyIssue, HistoryMoveFailure, HistoryMoveIssue,
};

/// `kind` done as administrator, ready to be undone.
fn done(files: &Files, kind: FileOpType, names: &[&str]) -> Arc<HistoryManager> {
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.brings(kind, names, &system), |_| Some(AGREES));
    assert_eq!(run.operation.status, OpStatus::Completed);
    run.history
}

fn undo(files: &Files, history: &HistoryManager, side: &Side) -> Result<(), AdministratorError> {
    let system = System::new(&files.closed, []);
    let id = history.next_undo().unwrap();
    replay_in(history, &id, Replay::Undo, side, &|change| {
        system.reach(change)
    })
    .map(drop)
}

fn moved(error: AdministratorError) -> HistoryMoveIssue {
    let AdministratorError::Failed(error) = error else {
        panic!("{error:?}");
    };
    let failure = error.get_ref().unwrap();
    failure.downcast_ref::<HistoryMoveFailure>().unwrap().issue
}

#[test]
fn a_copy_is_undone_without_a_redo() {
    let files = Files::new(&["a"]);
    fs::create_dir(files.mine("folder")).unwrap();
    fs::write(files.mine("folder/b"), "b").unwrap();
    let history = done(&files, FileOpType::Copy, &["a", "folder"]);
    let before = content(files.mine.path());
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    assert!(files.closed.names().is_empty());
    assert_eq!(content(files.mine.path()), before);
    let left = history.get_state();
    assert!(left.undo_stack.is_empty() && left.redo_stack.is_empty());
}

/// Its view is gone, and nothing is asked of the archive.
#[test]
fn a_copy_out_of_an_archive_is_undone() {
    let files = Files::new(&[]);
    fs::create_dir(files.mine("folder")).unwrap();
    fs::write(files.mine("folder/b"), "b").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("b", files.mine("folder/link")).unwrap();
    let history = done(&files, FileOpType::Copy, &["folder"]);
    fs::remove_dir_all(files.mine("folder")).unwrap();
    let mut entry = history.get_state().undo_stack.pop().unwrap();
    // As the history keeps such a copy.
    entry.details.copied_files = Some(Vec::new());
    for link in entry.details.created_links.iter_mut().flatten() {
        link.source = PathBuf::new();
    }
    let history = HistoryManager::new();
    history.push(entry);
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    assert!(files.closed.names().is_empty());
}

#[test]
fn a_move_into_the_folder_is_undone() {
    let files = Files::new(&["a"]);
    fs::create_dir_all(files.mine("folder/below")).unwrap();
    fs::write(files.mine("folder/below/b"), "b").unwrap();
    let before = content(files.mine.path());
    let history = done(&files, FileOpType::Move, &["a", "folder"]);
    assert!(files.mine_now().is_empty());
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    assert_eq!(content(files.mine.path()), before);
    assert!(files.closed.names().is_empty());
}

/// Those Windows keeps for old programs ask nothing where they may not be made, and come back
/// with their folder.
#[cfg(windows)]
#[test]
fn a_move_is_undone_with_the_hidden_links_it_left() {
    let files = Files::new(&["a"]);
    fs::create_dir(files.mine("folder")).unwrap();
    fs::write(files.mine("folder/b"), "b").unwrap();
    let link = files.mine("folder/My Music");
    hidden_junction(&link, files.mine.path());
    let leads = fs::read_link(&link).unwrap();
    // It takes files only.
    let there = files.mine("there");
    fs::create_dir(&there).unwrap();
    rights(&there, &["/deny", "*S-1-1-0:(AD)"]);
    files
        .closed
        .opened(|| fs::rename(&there, files.there("folder")).unwrap());
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let mut operation = files.brings(FileOpType::Move, &["a", "folder"], &system);
    let folder = files.mine("folder").to_string_lossy().into_owned();
    operation.resolutions = Some([(folder, ConflictAction::Replace)].into());
    let moved = run(operation, |item| item.administrator.then_some(AGREES));
    assert_eq!(moved.operation.status, OpStatus::Completed);
    assert_eq!(moved.asked.len(), 1);
    assert!(files.mine_now().is_empty());
    let entry = moved.history.next_undo().unwrap();
    let reach = System::new(&files.closed, []);
    let side = Side::new(&files.closed);
    let undone = replay_in(&moved.history, &entry, Replay::Undo, &side, &|change| {
        reach.reach(change)
    });
    assert!(undone.unwrap().links_left.is_empty());
    assert_eq!(fs::read(files.mine("folder/b")).unwrap(), b"b");
    assert_eq!(fs::read_link(&link).unwrap(), leads);
    assert_eq!(files.closed.names(), ["folder"]);
}

#[test]
fn a_move_out_of_the_folder_is_undone() {
    let files = Files::inside(&["a", "b"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.takes(&["a", "b"], &system), |_| Some(AGREES));
    assert!(files.closed.names().is_empty());
    undo(&files, &run.history, &Side::new(&files.closed)).unwrap();
    assert_eq!(files.inside_now(), same(&["a", "b"]));
    assert!(files.mine_now().is_empty());
}

/// Its name then stays until that program lets it go.
#[cfg(windows)]
#[test]
fn what_another_program_still_holds_counts_as_removed() {
    let files = Files::inside(&["a", "b"]);
    let held = fs::File::open(files.there("a")).unwrap();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let moved = run(files.takes(&["a", "b"], &system), |item| {
        item.administrator.then_some(AGREES)
    });
    assert_eq!(moved.operation.status, OpStatus::Completed);
    assert_eq!(moved.asked.len(), 1);
    assert_eq!(files.closed.names(), ["a"]);
    drop(held);
    assert!(files.closed.names().is_empty());

    let history = done(&files, FileOpType::Copy, &["a", "b"]);
    let held = fs::File::open(files.there("a")).unwrap();
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    drop(held);
    assert!(files.closed.names().is_empty());
}

#[test]
fn a_copy_changed_since_is_kept_with_all_the_others() {
    let files = Files::new(&["a", "b"]);
    let history = done(&files, FileOpType::Move, &["a", "b"]);
    files.closed.opened(|| {
        // The rights it took there let nobody write it in place on Windows.
        #[cfg(windows)]
        fs::remove_file(files.there("b")).unwrap();
        fs::write(files.there("b"), "mine now").unwrap();
    });
    let side = Side::new(&files.closed);
    let error = undo(&files, &history, &side).unwrap_err();
    assert_eq!(moved(error), HistoryMoveIssue::Changed);
    assert_eq!(side.changes(), 0);
    assert!(files.mine_now().is_empty());
    assert_eq!(files.closed.names(), ["a", "b"]);
    // The entry waits, as it was.
    let entry = history.get_state().undo_stack.pop().unwrap();
    assert_eq!(entry.details.moved_files.unwrap().len(), 2);
}

#[test]
fn an_item_in_the_old_place_is_kept() {
    let files = Files::new(&["a", "b"]);
    let history = done(&files, FileOpType::Move, &["a", "b"]);
    fs::write(files.mine("b"), "another").unwrap();
    let side = Side::new(&files.closed);
    let error = undo(&files, &history, &side).unwrap_err();
    assert_eq!(moved(error), HistoryMoveIssue::Conflict);
    assert_eq!(side.changes(), 0);
    assert_eq!(fs::read(files.mine("b")).unwrap(), b"another");
    assert_eq!(files.mine_now(), ["b"]);
    assert_eq!(files.inside_now(), same(&["a", "b"]));
}

#[test]
fn the_last_copy_is_not_undone() {
    let files = Files::new(&["a", "b"]);
    let history = done(&files, FileOpType::Copy, &["a", "b"]);
    fs::remove_file(files.mine("a")).unwrap();
    let side = Side::new(&files.closed);
    let error = undo(&files, &history, &side).unwrap_err();
    let AdministratorError::Failed(error) = error else {
        panic!("{error:?}");
    };
    let failure = error
        .get_ref()
        .unwrap()
        .downcast_ref::<HistoryCopyFailure>();
    assert_eq!(failure.unwrap().issue, HistoryCopyIssue::OnlyCopy);
    assert_eq!(side.changes(), 0);
    assert_eq!(files.inside_now(), same(&["a", "b"]));
}

/// At each step, every file is whole somewhere, and another Undo ends the work.
#[test]
fn an_undo_stopped_midway_loses_nothing_and_goes_on() {
    let names = ["a", "b", "c"];
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let files = Files::new(&names);
        let history = done(&files, kind.clone(), &names);
        let side = Side::new(&files.closed).with(|item| item.ends_with("b").then(lost));
        undo(&files, &history, &side).unwrap_err();
        // All are back, and one copy at least is still beside its source.
        for name in names {
            assert_eq!(fs::read(files.mine(name)).unwrap(), name.as_bytes());
        }
        assert!(files.closed.names().len() < 3 && !files.closed.names().is_empty());
        let entry = history.get_state().undo_stack.pop().unwrap();
        assert_eq!(entry.reach, HistoryReach::UndoOnly);
        undo(&files, &history, &Side::new(&files.closed)).unwrap();
        assert!(files.closed.names().is_empty());
        assert_eq!(files.mine_now(), names);
        assert_eq!(history.next_undo(), None);
    }
}

#[test]
fn a_file_that_cannot_go_back_stays_where_it_is() {
    let files = Files::inside(&["a", "b"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.takes(&["a", "b"], &system), |_| Some(AGREES));
    let side = Side::new(&files.closed).with(|item| item.ends_with("a").then(refused));
    undo(&files, &run.history, &side).unwrap_err();
    assert_eq!(files.mine_now(), ["a"]);
    assert_eq!(files.inside_now(), same(&["b"]));
    // Its name is taken in the time between.
    let side = Side::new(&files.closed);
    *side.rival.lock().unwrap() = Some("a");
    let error = undo(&files, &run.history, &side).unwrap_err();
    assert_eq!(moved(error), HistoryMoveIssue::Conflict);
    assert_eq!(files.mine_now(), ["a"]);
    assert_eq!(files.closed.names(), ["a", "b"]);
    assert_eq!(fs::read(files.there("a")).unwrap(), b"rival");
}

#[cfg(unix)]
#[test]
fn links_go_back() {
    let files = Files::new(&["a"]);
    std::os::unix::fs::symlink("a", files.mine("link")).unwrap();
    let before = files.mine_now();
    let history = done(&files, FileOpType::Move, &["link", "a"]);
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    assert_eq!(files.mine_now(), before);
    assert_eq!(fs::read_link(files.mine("link")).unwrap(), Path::new("a"));
    assert!(files.closed.names().is_empty());
}

fn only_copy(error: AdministratorError) -> bool {
    let AdministratorError::Failed(error) = error else {
        panic!("{error:?}");
    };
    let failure = error.get_ref().unwrap();
    let failure = failure.downcast_ref::<HistoryCopyFailure>().unwrap();
    failure.issue == HistoryCopyIssue::OnlyCopy
}

/// What is there under the name of a source put back may be another file by the next Undo.
#[test]
fn a_moved_file_stays_when_its_source_is_another_one() {
    let files = Files::new(&["a", "b"]);
    let history = done(&files, FileOpType::Move, &["a", "b"]);
    let side = Side::new(&files.closed).with(|_| Some(lost()));
    undo(&files, &history, &side).unwrap_err();
    assert_eq!(files.mine_now(), ["a", "b"]);
    assert_eq!(files.closed.names(), ["a", "b"]);
    fs::remove_file(files.mine("a")).unwrap();
    fs::write(files.mine("a"), "quite another").unwrap();
    let side = Side::new(&files.closed);
    assert!(only_copy(undo(&files, &history, &side).unwrap_err()));
    assert_eq!(side.changes(), 0);
    assert_eq!(files.inside_now(), same(&["a", "b"]));
    assert_eq!(fs::read(files.mine("a")).unwrap(), b"quite another");
    // The user puts it elsewhere: the moved one comes back.
    fs::rename(files.mine("a"), files.mine("other")).unwrap();
    undo(&files, &history, &Side::new(&files.closed)).unwrap();
    assert_eq!(fs::read(files.mine("a")).unwrap(), b"a");
    assert!(files.closed.names().is_empty());
}

/// A side that disappears while it copies back leaves half a file under the source's name.
#[test]
fn an_undo_whose_administrator_disappears_can_be_done_again() {
    let names = ["a-long", "b-long"];
    let files = Files::inside(&names);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.takes(&names, &system), |_| Some(AGREES));
    for _ in 0..2 {
        let side = Side::new(&files.closed).with(|_| Some(lost()));
        undo(&files, &run.history, &side).unwrap_err();
        assert_eq!(files.mine_now(), names);
        assert_eq!(files.closed.names().len(), 1);
    }
    if !everywhere_at_home() {
        // The user's rights cannot remove it, and say so: an administrator is asked for.
        let mut entry = last(&run);
        let refused = crate::systems::history_file_undo::undo(&mut entry.details);
        let code = if cfg!(windows) { 5 } else { 13 };
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(&format!("(os error {code})")), "{refused}");
        let half = files.closed.names().remove(0);
        assert_eq!(fs::read(files.there(&half)).unwrap(), &half.as_bytes()[..3]);
    }
    undo(&files, &run.history, &Side::new(&files.closed)).unwrap();
    assert_eq!(files.inside_now(), same(&names));
    assert!(files.mine_now().is_empty());
}

#[test]
fn half_a_file_written_since_is_kept() {
    let files = Files::inside(&["a-long"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.takes(&["a-long"], &system), |_| Some(AGREES));
    let side = Side::new(&files.closed).with(|_| Some(lost()));
    undo(&files, &run.history, &side).unwrap_err();
    files.closed.append("a-long", b" mine");
    let side = Side::new(&files.closed);
    let error = undo(&files, &run.history, &side).unwrap_err();
    assert_eq!(moved(error), HistoryMoveIssue::Conflict);
    assert_eq!(side.changes(), 0);
    assert_eq!(fs::read(files.there("a-long")).unwrap(), b"a-l mine");
    assert_eq!(files.mine_now(), ["a-long"]);
}

/// Written while the first copies are being removed: those that are left stay.
#[test]
fn a_source_written_during_the_undo_keeps_its_copy() {
    let names: Vec<String> = (0..70).map(|index| format!("{index:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let files = Files::new(&names);
    let history = done(&files, FileOpType::Move, &names);
    // Two Undo put them all back, without removing a copy.
    for _ in 0..2 {
        let side = Side::new(&files.closed).with(|_| Some(lost()));
        undo(&files, &history, &side).unwrap_err();
    }
    assert_eq!(files.mine_now(), names);
    assert_eq!(files.closed.names(), names);
    let mine = files.mine.path().to_path_buf();
    let mut before = names.len();
    let side = Side::new(&files.closed).with(move |_| {
        for index in 0..std::mem::take(&mut before) {
            fs::write(mine.join(format!("{index:02}")), "later").unwrap();
        }
        None
    });
    assert!(only_copy(undo(&files, &history, &side).unwrap_err()));
    assert_eq!(files.closed.names().len(), 6);
}

#[cfg(unix)]
#[test]
fn a_moved_link_stays_when_its_source_is_another_one() {
    use std::os::unix::fs::symlink;
    let files = Files::new(&[]);
    symlink("a", files.mine("link")).unwrap();
    let history = done(&files, FileOpType::Move, &["link"]);
    let side = Side::new(&files.closed).with(|_| Some(lost()));
    undo(&files, &history, &side).unwrap_err();
    fs::remove_file(files.mine("link")).unwrap();
    symlink("b", files.mine("link")).unwrap();
    assert!(only_copy(
        undo(&files, &history, &Side::new(&files.closed)).unwrap_err()
    ));
    // With the user's rights too, had they been enough.
    files.closed.set(false);
    let mut entry = history.get_state().undo_stack.pop().unwrap();
    let refused = crate::systems::history_file_undo::undo(&mut entry.details).unwrap_err();
    assert!(matches!(
        refused,
        crate::models::CommandError::HistoryCopy(_)
    ));
    files.closed.set(true);
    assert_eq!(fs::read_link(files.there("link")).unwrap(), Path::new("a"));
    fs::remove_file(files.mine("link")).unwrap();
    symlink("a", files.mine("link")).unwrap();
    // Removed, but its answer is lost: the next Undo has nothing left to do.
    let side = Side::new(&files.closed);
    *side.last.lock().unwrap() = Some("link");
    undo(&files, &history, &side).unwrap();
    assert!(files.closed.names().is_empty());
    assert_eq!(files.mine_now(), ["link"]);
}

/// A folder made again, its answer lost, is known by the next Undo.
#[test]
fn a_folder_put_back_without_an_answer_is_known_again() {
    let files = Files::inside(&[]);
    files
        .closed
        .opened(|| fs::create_dir(files.there("folder")).unwrap());
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = run(files.takes(&["folder"], &system), |_| Some(AGREES));
    let side = Side::new(&files.closed);
    *side.last.lock().unwrap() = Some("folder");
    undo(&files, &run.history, &side).unwrap_err();
    assert_eq!(files.closed.names(), ["folder"]);
    undo(&files, &run.history, &Side::new(&files.closed)).unwrap();
    assert_eq!(files.closed.names(), ["folder"]);
    assert!(files.mine_now().is_empty());
}
