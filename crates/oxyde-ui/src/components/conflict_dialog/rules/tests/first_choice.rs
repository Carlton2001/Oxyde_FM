//! What the choices made on one conflict decide for the others.
use super::super::ConflictDialogState;
use super::outcome;
use oxyde_platform_api::models::ConflictAction::{self, KeepBoth, Replace, Skip};
use oxyde_platform_api::models::{ConflictEntry, FileEntry};

const PATHS: [(&str, bool); 6] = [
    ("d", true),
    ("d/a", false),
    ("d/sub", true),
    ("d/sub/b", false),
    ("d/sub/c", false),
    ("e", false),
];

fn conflicts() -> Vec<ConflictEntry> {
    let entry = |(path, is_dir): (&str, bool)| FileEntry {
        path: path.into(),
        is_dir,
        ..Default::default()
    };
    let conflict = |item: (&str, bool)| ConflictEntry {
        name: item.0.into(),
        source: entry(item),
        target: entry(item),
    };
    PATHS.map(conflict).into()
}

/// What becomes of `d`, `d/a`, `d/sub`, `d/sub/b`, `d/sub/c` and `e` after `choices`.
fn after(choices: &[(&str, ConflictAction)]) -> [ConflictAction; 6] {
    let conflicts = conflicts();
    let mut state = ConflictDialogState {
        advanced: true,
        ..Default::default()
    };
    for (path, action) in choices {
        let index = PATHS.iter().position(|(known, _)| known == path).unwrap();
        state.record_choice(&conflicts, index, *action);
    }
    [0, 1, 2, 3, 4, 5].map(|index| outcome(&state, &conflicts[index]).unwrap())
}

#[test]
fn what_the_first_folder_holds_takes_its_choice_and_never_the_opposite() {
    let [r, k, s] = [Replace, KeepBoth, Skip];
    assert_eq!(after(&[("d/sub", Skip)]), [r, r, s, s, s, r]);
    assert_eq!(after(&[("d/sub", Replace)]), [r, s, r, r, r, s]);
    assert_eq!(after(&[("d/sub", KeepBoth)]), [r, s, k, k, k, s]);
    assert_eq!(after(&[("d", Skip)]), [s, s, s, s, s, r]);
}

#[test]
fn the_folders_holding_the_first_item_let_it_go() {
    let [r, k, s] = [Replace, KeepBoth, Skip];
    assert_eq!(after(&[("d/sub/b", Replace)]), [r, s, r, r, s, s]);
    assert_eq!(after(&[("d/a", KeepBoth)]), [r, k, s, s, s, s]);
}

#[test]
fn an_automatic_choice_follows_the_nearest_folder_that_was_chosen() {
    let [r, s] = [Replace, Skip];
    let choices = [("d", Skip), ("d/sub", Replace), ("d", Skip)];
    assert_eq!(after(&choices), [s, s, r, r, r, r]);
    let choices = [("d/sub", Skip), ("d", Skip), ("d", Replace)];
    assert_eq!(after(&choices), [r, r, s, s, s, r]);
}

#[test]
fn a_choice_for_all_leaves_what_was_settled() {
    let conflicts = conflicts();
    let mut state = ConflictDialogState::default();
    let left = |state: &ConflictDialogState| -> Vec<_> {
        let left = state.unsettled(&conflicts);
        left.map(|(index, _)| PATHS[index].0).collect()
    };
    assert_eq!(left(&state), PATHS.map(|(path, _)| path));
    state.record_choice(&conflicts, 1, Skip);
    assert_eq!(left(&state), ["d", "d/sub", "d/sub/b", "d/sub/c", "e"]);
    state.record_choice(&conflicts, 2, Skip);
    assert_eq!(left(&state), ["d", "e"]);

    // An automatic decision is none of the user's.
    state.advanced = true;
    state.record_choice(&conflicts, 5, Replace);
    assert_eq!(left(&state), ["d"]);
    let all: Vec<_> = state
        .unsettled(&conflicts)
        .map(|(index, _)| index)
        .collect();
    state.record_choices(&conflicts, &all, Replace);
    let decided = |index: usize| outcome(&state, &conflicts[index]).unwrap();
    let expected = [Replace, Skip, Skip, Skip, Skip, Replace];
    assert_eq!([0, 1, 2, 3, 4, 5].map(decided), expected);
}
