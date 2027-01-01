//! Which conflict is asked about after a choice.
use super::super::ConflictDialogState;
use oxyde_platform_api::models::ConflictAction::{KeepBoth, Skip};
use oxyde_platform_api::models::{ConflictEntry, FileEntry};

fn conflicts(paths: &[(&str, bool)]) -> Vec<ConflictEntry> {
    let conflict = |&(path, is_dir): &(&str, bool)| ConflictEntry {
        name: path.into(),
        source: FileEntry {
            path: path.into(),
            is_dir,
            ..Default::default()
        },
        target: FileEntry {
            is_dir,
            ..Default::default()
        },
    };
    paths.iter().map(conflict).collect()
}

#[test]
fn back_from_the_advanced_list_an_automatic_decision_is_still_asked() {
    let conflicts = conflicts(&[("a", false), ("b", false), ("c", false)]);
    let mut state = ConflictDialogState {
        advanced: true,
        ..Default::default()
    };
    state.record_choice(&conflicts, 0, Skip);
    state.selected = state.next_to_ask(&conflicts).unwrap();
    assert_eq!(state.selected, 1);

    state.advanced = false;
    state.record_choice(&conflicts, 1, Skip);
    state.selected = state.next_to_ask(&conflicts).unwrap();
    assert_eq!(state.selected, 2, "replaced without a question");
    state.record_choice(&conflicts, 2, Skip);
    assert_eq!(state.next_to_ask(&conflicts), None);
}

#[test]
fn what_a_chosen_folder_holds_is_not_asked() {
    let conflicts = conflicts(&[("d", true), ("d/a", false), ("e", false)]);
    for advanced in [false, true] {
        let mut state = ConflictDialogState {
            advanced,
            ..Default::default()
        };
        state.record_choice(&conflicts, 0, KeepBoth);
        state.advanced = false;
        assert_eq!(state.next_to_ask(&conflicts), Some(2));
    }
}
