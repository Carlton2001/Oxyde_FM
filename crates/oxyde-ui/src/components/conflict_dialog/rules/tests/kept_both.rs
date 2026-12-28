use super::super::ConflictDialogState;
use super::{decision, kept_with, outcome, replaceable, Counts};
use oxyde_platform_api::models::ConflictAction::{self, KeepBoth, Replace, Skip};
use oxyde_platform_api::models::{ConflictEntry, FileEntry};

/// `album` with `album/sous`, both folders, and a file in each, then a file apart.
fn conflicts() -> Vec<ConflictEntry> {
    [
        ("album", true),
        ("album/a", false),
        ("album/sous", true),
        ("album/sous/b", false),
        ("c", false),
    ]
    .map(|(path, is_dir)| between(path, is_dir, is_dir))
    .into()
}

fn between(path: &str, is_dir: bool, over_dir: bool) -> ConflictEntry {
    let entry = |is_dir| FileEntry {
        path: path.into(),
        is_dir,
        ..Default::default()
    };
    ConflictEntry {
        name: path.into(),
        source: entry(is_dir),
        target: entry(over_dir),
    }
}

fn outcomes(state: &ConflictDialogState, conflicts: &[ConflictEntry]) -> Vec<ConflictAction> {
    let completed = state.completed_resolutions(conflicts);
    let shown = conflicts.iter().map(|conflict| {
        let shown = outcome(state, conflict).unwrap();
        // What is shown is what the transfer does.
        assert_eq!(completed[&conflict.source.path], shown);
        shown
    });
    shown.collect()
}

fn advanced() -> ConflictDialogState {
    ConflictDialogState {
        advanced: true,
        ..Default::default()
    }
}

#[test]
fn keeping_both_first_replaces_nothing_elsewhere() {
    let conflicts = conflicts();
    let mut state = advanced();
    state.record_choice(&conflicts, 4, KeepBoth);
    let expected = [Skip, Skip, Skip, Skip, KeepBoth];
    assert_eq!(outcomes(&state, &conflicts), expected);
    assert!(state.automatic.contains("album/a"));
}

#[test]
fn a_folder_kept_with_another_takes_along_all_it_holds() {
    let conflicts = conflicts();
    let mut state = advanced();
    state.record_choice(&conflicts, 1, Replace);
    state.record_choice(&conflicts, 3, Skip);
    state.record_choice(&conflicts, 0, KeepBoth);
    let expected = [KeepBoth, KeepBoth, KeepBoth, KeepBoth, Skip];
    assert_eq!(outcomes(&state, &conflicts), expected);
    assert_eq!(kept_with(&state, "album/sous/b"), Some("album"));
    assert_eq!(kept_with(&state, "album"), None);
    // They meet no conflict any more: the folder alone is counted.
    let counts = Counts {
        keep: 1,
        skip: 1,
        ..Default::default()
    };
    assert_eq!(state.counts(&conflicts), counts);

    // Merged after all, it gives each of them its own decision back.
    state.record_choice(&conflicts, 0, Replace);
    let expected = [Replace, Replace, Replace, Skip, Skip];
    assert_eq!(outcomes(&state, &conflicts), expected);
}

#[test]
fn a_folder_kept_in_a_merged_one_takes_along_only_what_it_holds() {
    let conflicts = conflicts();
    let mut state = ConflictDialogState::default();
    state.record_choice(&conflicts, 0, Replace);
    state.record_choice(&conflicts, 2, KeepBoth);
    assert_eq!(decision(&state, "c"), None);
    assert_eq!(state.counts(&conflicts).undecided, 1);
    state.record_choice(&conflicts, 4, Skip);
    let expected = [Replace, Replace, KeepBoth, KeepBoth, Skip];
    assert_eq!(outcomes(&state, &conflicts), expected);
}

#[test]
fn a_file_and_a_folder_are_both_kept_where_the_others_are_replaced() {
    let conflicts = vec![
        between("a", false, false),
        between("b", false, true),
        between("c", true, false),
        between("d", true, true),
    ];
    let replaced: Vec<bool> = conflicts.iter().map(replaceable).collect();
    assert_eq!(replaced, [true, false, false, true]);
    let mut state = ConflictDialogState::default();
    state.record_choices(&conflicts, &[0, 1, 2, 3], Replace);
    let expected = [Replace, KeepBoth, KeepBoth, Replace];
    assert_eq!(outcomes(&state, &conflicts), expected);
    assert_eq!(state.counts(&conflicts).keep, 2);
    // The other decisions apply to them as to any.
    state.record_choices(&conflicts, &[0, 1, 2, 3], Skip);
    assert_eq!(outcomes(&state, &conflicts), [Skip; 4]);
}

#[test]
fn a_link_replaces_a_file_or_a_link_but_no_folder() {
    let link = |mut entry: ConflictEntry| {
        entry.source.is_symlink = true;
        entry
    };
    assert!(replaceable(&link(between("a", true, false))));
    assert!(!replaceable(&link(between("a", true, true))));
    let mut both = link(between("a", true, true));
    both.target.is_symlink = true;
    assert!(replaceable(&both));
    let linked = |mut entry: ConflictEntry| {
        entry.target.is_symlink = true;
        entry
    };
    // Nothing merges into the folder a link leads to, and only a link replaces one.
    assert!(!replaceable(&linked(between("a", true, true))));
    assert!(!replaceable(&linked(between("a", true, false))));
    assert!(!replaceable(&linked(between("a", false, false))));
    assert!(!replaceable(&linked(between("a", false, true))));
}
