use super::{moved, several_folders, Checks};
use std::collections::HashSet;
use std::path::PathBuf;

#[test]
fn rows_move_before_a_row_above_and_after_a_row_below() {
    assert_eq!(moved(5, &[3], 1), Some(vec![0, 3, 1, 2, 4]));
    assert_eq!(moved(5, &[1], 3), Some(vec![0, 2, 3, 1, 4]));
    assert_eq!(moved(5, &[4, 1], 2), Some(vec![0, 1, 4, 2, 3]));
    assert_eq!(moved(5, &[0, 1], 4), Some(vec![2, 3, 4, 0, 1]));
}

#[test]
fn nothing_moves_onto_itself_or_out_of_the_list() {
    assert_eq!(moved(5, &[2], 2), None);
    assert_eq!(moved(5, &[], 2), None);
    assert_eq!(moved(5, &[2], 7), None);
    assert_eq!(moved(5, &[1, 2], 1), None);
}

fn checks(excluded: &[&str], visible: &[usize]) -> (usize, bool, bool) {
    let paths = ["d/a", "d/b", "d/c"].map(PathBuf::from);
    let excluded: HashSet<PathBuf> = excluded.iter().map(PathBuf::from).collect();
    let read = Checks::read(&paths, &excluded, visible);
    (read.included, read.checked, read.mixed)
}

#[test]
fn the_header_checks_follow_the_rows_shown_and_the_total_the_whole_list() {
    assert_eq!(checks(&[], &[0, 1, 2]), (3, true, false));
    assert_eq!(checks(&["d/b"], &[0, 1, 2]), (2, false, true));
    // The filter hides the unchecked row, then shows it alone.
    assert_eq!(checks(&["d/b"], &[0, 2]), (2, true, false));
    assert_eq!(checks(&["d/b"], &[1]), (2, false, false));
    assert_eq!(
        checks(&["d/a", "d/b", "d/c"], &[0, 1, 2]),
        (0, false, false)
    );
    assert_eq!(checks(&[], &[]), (3, false, false));
    let none = Checks::read(&[], &HashSet::new(), &[]);
    assert_eq!(none, Checks::default());
}

#[test]
fn entries_of_one_folder_are_told_from_those_of_several() {
    let several = |paths: &[&str]| {
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        several_folders(&paths)
    };
    assert!(!several(&[]));
    assert!(!several(&["d/a"]));
    assert!(!several(&["d/a", "d/b"]));
    assert!(several(&["d/a", "d/b", "e/a"]));
}
