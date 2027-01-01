use super::ConflictDialogState;
use oxyde_platform_api::models::{ConflictAction, ConflictEntry, FileEntry};
use std::collections::{HashMap, HashSet};

impl ConflictDialogState {
    #[cfg(test)]
    pub(super) fn record_choice(
        &mut self,
        conflicts: &[ConflictEntry],
        index: usize,
        action: ConflictAction,
    ) {
        self.record_choices(conflicts, &[index], action);
    }

    /// [`Self::record_choice`] for each of `indices` in turn, the automatic decisions updated
    /// in one pass over the conflicts. The first choice of the advanced list gives the other
    /// conflicts the opposite one, but the folders holding the chosen item merge. What a
    /// chosen folder holds takes the choice made on it, unless a nearer one was made.
    pub(super) fn record_choices(
        &mut self,
        conflicts: &[ConflictEntry],
        indices: &[usize],
        action: ConflictAction,
    ) {
        let Some(&index) = indices.first() else {
            return;
        };
        if self.advanced && !self.opposite_initialized {
            self.opposite_initialized = true;
            let above: HashSet<_> = ancestors(&conflicts[index].source.path).collect();
            // Nothing is replaced for having kept both elsewhere.
            let opposite = match action {
                ConflictAction::Skip => ConflictAction::Replace,
                ConflictAction::Replace | ConflictAction::KeepBoth => ConflictAction::Skip,
            };
            let remaining: Vec<_> = conflicts
                .iter()
                .enumerate()
                .filter(|(i, c)| *i != index && decision(self, &c.source.path).is_none())
                .map(|(_, c)| c.source.path.clone())
                .collect();
            for path in remaining {
                let action = match above.contains(path.as_str()) {
                    true => ConflictAction::Replace,
                    false => opposite,
                };
                self.resolutions.insert(path.clone(), action);
                self.automatic.insert(path);
            }
        }
        let mut folders = HashSet::new();
        for &index in indices {
            let selected = &conflicts[index];
            self.resolutions
                .insert(selected.source.path.clone(), action);
            self.automatic.remove(&selected.source.path);
            if action == ConflictAction::KeepBoth && selected.source.is_dir {
                self.kept.insert(selected.source.path.clone());
            } else {
                self.kept.remove(&selected.source.path);
            }
            if selected.source.is_dir {
                folders.insert(selected.source.path.as_str());
            }
        }
        if folders.is_empty() {
            return;
        }
        for c in conflicts {
            let path = c.source.path.as_str();
            if self.automatic.contains(path)
                && chosen_above(self, path).is_some_and(|folder| folders.contains(folder))
            {
                self.resolutions.insert(path.to_string(), action);
            }
        }
    }

    /// The conflicts that the user settled neither by themselves nor with a folder: what is
    /// chosen for all applies to them alone.
    pub(super) fn unsettled<'a>(
        &'a self,
        conflicts: &'a [ConflictEntry],
    ) -> impl Iterator<Item = (usize, &'a ConflictEntry)> {
        conflicts.iter().enumerate().filter(|(_, conflict)| {
            let path = conflict.source.path.as_str();
            // Asked at each frame: no path is walked before a first choice.
            self.resolutions.is_empty() || !self.is_settled(path)
        })
    }

    /// The conflict to ask about after the selected one. Without the advanced list, which shows
    /// the automatic decisions and waits for its own button, each one the user did not settle
    /// is asked: the transfer starts after the last.
    pub(super) fn next_to_ask(&self, conflicts: &[ConflictEntry]) -> Option<usize> {
        let mut after = (self.selected + 1..conflicts.len()).chain(0..self.selected);
        if !self.advanced {
            return after.find(|&i| !self.is_settled(&conflicts[i].source.path));
        }
        let visible: HashSet<_> = filtered_indices(conflicts, self).into_iter().collect();
        after.find(|i| {
            let path = &conflicts[*i].source.path;
            visible.contains(i)
                && (decision(self, path).is_none()
                    || (self.automatic.contains(path) && kept_with(self, path).is_none()))
        })
    }

    /// Whether the user chose for `path` itself or for a folder holding it.
    fn is_settled(&self, path: &str) -> bool {
        chosen(self, path) || chosen_above(self, path).is_some()
    }

    pub(super) fn counts(&self, conflicts: &[ConflictEntry]) -> Counts {
        let mut counts = Counts::default();
        for conflict in conflicts {
            if kept_with(self, &conflict.source.path).is_some() {
                continue;
            }
            *match outcome(self, conflict) {
                Some(ConflictAction::Replace) => &mut counts.replace,
                Some(ConflictAction::KeepBoth) => &mut counts.keep,
                Some(ConflictAction::Skip) => &mut counts.skip,
                None => &mut counts.undecided,
            } += 1;
        }
        counts
    }

    /// What the transfer of `paths` is given: those from which something goes, and the
    /// decision of each conflict.
    pub(crate) fn decided(
        &self,
        paths: Vec<String>,
        conflicts: &[ConflictEntry],
    ) -> (Vec<String>, HashMap<String, ConflictAction>) {
        let resolutions = self.completed_resolutions(conflicts);
        (actionable_transfer_paths(paths, &resolutions), resolutions)
    }

    /// The queue rechecks conflicts, so every known pair needs an explicit decision.
    /// Unanswered pairs are skipped; newly appearing conflicts still fail that check.
    pub(super) fn completed_resolutions(
        &self,
        conflicts: &[ConflictEntry],
    ) -> HashMap<String, ConflictAction> {
        let decided = conflicts.iter().map(|conflict| {
            let action = outcome(self, conflict).unwrap_or(ConflictAction::Skip);
            (conflict.source.path.clone(), action)
        });
        decided.collect()
    }
}

/// Without the sources skipped with all they hold.
fn actionable_transfer_paths(
    paths: Vec<String>,
    resolutions: &HashMap<String, ConflictAction>,
) -> Vec<String> {
    let goes = |action: &ConflictAction| *action != ConflictAction::Skip;
    let going = resolutions.iter().filter(|(_, action)| goes(action));
    let giving: HashSet<&str> = going.flat_map(|(path, _)| ancestors(path)).collect();
    let gives =
        |path: &String| resolutions.get(path).is_none_or(goes) || giving.contains(path.as_str());
    paths.into_iter().filter(gives).collect()
}

/// How many conflicts each decision settles. What a folder kept with another one holds
/// meets no conflict any more, and counts nowhere.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub replace: usize,
    pub keep: usize,
    pub skip: usize,
    pub undecided: usize,
}

/// Whether the new item can take the place of the existing one, as the transfer does it: a
/// folder merges into a folder, a file replaces a file, and a link replaces either a file or
/// a link.
pub(super) fn replaceable(conflict: &ConflictEntry) -> bool {
    let link = |entry: &FileEntry| entry.is_symlink || entry.is_junction;
    let folder = |entry: &FileEntry| entry.is_dir && !link(entry);
    let (source, target) = (&conflict.source, &conflict.target);
    if folder(source) {
        folder(target)
    } else {
        !folder(target) && (link(source) || !link(target))
    }
}

/// Whether the user chose for `path` itself.
fn chosen(state: &ConflictDialogState, path: &str) -> bool {
    state.resolutions.contains_key(path) && !state.automatic.contains(path)
}

/// The nearest folder holding `path` that the user chose for.
fn chosen_above<'a>(state: &ConflictDialogState, path: &'a str) -> Option<&'a str> {
    ancestors(path).find(|folder| chosen(state, folder))
}

/// What becomes of `conflict` as things stand. Both items are kept when « Replace », which
/// a folder or all the conflicts were given, does not apply to it.
pub(super) fn outcome(
    state: &ConflictDialogState,
    conflict: &ConflictEntry,
) -> Option<ConflictAction> {
    let action = decision(state, &conflict.source.path)?;
    if action == ConflictAction::Replace && !replaceable(conflict) {
        return Some(ConflictAction::KeepBoth);
    }
    Some(action)
}

/// The folder, kept with another one, that takes `path` along whatever was decided for it.
pub(super) fn kept_with<'a>(state: &ConflictDialogState, path: &'a str) -> Option<&'a str> {
    if state.kept.is_empty() {
        return None;
    }
    ancestors(path).find(|folder| state.kept.contains(*folder))
}
/// FAT and exFAT keep modification times to 2 s: a copy there is not "newer" for it.
pub(super) const SAME_TIME_MS: u64 = 2_000;

pub(super) fn category(c: &ConflictEntry) -> usize {
    let same_time = c.source.modified.abs_diff(c.target.modified) <= SAME_TIME_MS;
    // A folder's size is not its content, often not even computed: never "identical".
    let files = !c.source.is_dir && !c.target.is_dir;
    if same_time && files && c.source.size == c.target.size {
        1
    } else if same_time {
        0
    } else if c.source.modified > c.target.modified {
        2
    } else {
        3
    }
}
pub(super) fn parent(path: &str) -> &str {
    path.rfind(std::path::is_separator)
        .map_or("", |i| &path[..=i])
}
pub(super) fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    let mut remaining = path;
    std::iter::from_fn(move || {
        let i = remaining.rfind(std::path::is_separator)?;
        remaining = &remaining[..i];
        Some(remaining)
    })
}
pub(super) fn decision(state: &ConflictDialogState, path: &str) -> Option<ConflictAction> {
    // Asked for every conflict at each frame: no path is walked before a first choice.
    if state.resolutions.is_empty() {
        return None;
    }
    if kept_with(state, path).is_some() {
        return Some(ConflictAction::KeepBoth);
    }
    state
        .resolutions
        .get(path)
        .copied()
        .or_else(|| ancestors(path).find_map(|p| state.resolutions.get(p).copied()))
}
pub(super) fn filtered_indices(
    conflicts: &[ConflictEntry],
    state: &ConflictDialogState,
) -> Vec<usize> {
    let query = state.query.to_lowercase();
    // Without a query or a folded folder, nothing is lowercased or walked: it runs per frame.
    conflicts
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            (state.filter == 0 || category(c) == state.filter)
                && (query.is_empty() || c.name.to_lowercase().contains(&query))
                && (state.collapsed.is_empty()
                    || !ancestors(&c.source.path).any(|a| state.collapsed.contains(a)))
        })
        .map(|(i, _)| i)
        .collect()
}
#[cfg(test)]
#[path = "rules/tests/applied.rs"]
mod applied_tests;

#[cfg(test)]
#[path = "rules/tests/bulk.rs"]
mod bulk_tests;

#[cfg(test)]
#[path = "rules/tests/first_choice.rs"]
mod first_choice_tests;

#[cfg(test)]
#[path = "rules/tests/kept_both.rs"]
mod kept_both_tests;

#[cfg(test)]
#[path = "rules/tests/next.rs"]
mod next_tests;

#[cfg(test)]
#[path = "rules/tests/skip.rs"]
mod skip_tests;

#[cfg(test)]
mod tests {
    use super::{category, decision, filtered_indices, ConflictDialogState};
    use oxyde_platform_api::models::{ConflictAction, ConflictEntry, FileEntry};
    fn conflict(path: &str, source_time: u64, target_time: u64, size: u64) -> ConflictEntry {
        ConflictEntry {
            name: path.rsplit('/').next().unwrap().into(),
            source: FileEntry {
                path: path.into(),
                modified: source_time,
                size,
                ..Default::default()
            },
            target: FileEntry {
                modified: target_time,
                size,
                ..Default::default()
            },
        }
    }
    #[test]
    fn categories_compare_source_to_target_and_require_equal_sizes() {
        assert_eq!(category(&conflict("a", 10_000, 1, 10)), 2);
        assert_eq!(category(&conflict("a", 1, 10_000, 10)), 3);
        assert_eq!(category(&conflict("a", 1, 1, 10)), 1);
        // A copy to FAT rounds its time up to 2 s.
        assert_eq!(category(&conflict("a", 10_000, 11_990, 10)), 1);
        let mut c = conflict("a", 1, 1, 10);
        c.target.size = 20;
        assert_eq!(category(&c), 0);
        let mut c = conflict("a", 1, 1, 0);
        c.source.is_dir = true;
        c.target.is_dir = true;
        assert_eq!(category(&c), 0);
    }
    #[test]
    fn closest_parent_decision_is_inherited_and_explicit_choice_wins() {
        let sep = std::path::MAIN_SEPARATOR;
        let path = |parts: &[&str]| parts.join(&sep.to_string());
        let mut state = ConflictDialogState::default();
        state
            .resolutions
            .insert(path(&["", "folder"]), ConflictAction::Skip);
        assert_eq!(
            decision(&state, &path(&["", "folder", "sub", "file"])),
            Some(ConflictAction::Skip)
        );
        assert_eq!(decision(&state, &path(&["", "folder-other", "file"])), None);
        state
            .resolutions
            .insert(path(&["", "folder", "sub"]), ConflictAction::Replace);
        assert_eq!(
            decision(&state, &path(&["", "folder", "sub", "file"])),
            Some(ConflictAction::Replace)
        );
        state
            .resolutions
            .insert(path(&["", "folder", "sub", "file"]), ConflictAction::Skip);
        assert_eq!(
            decision(&state, &path(&["", "folder", "sub", "file"])),
            Some(ConflictAction::Skip)
        );
    }
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn a_backslash_is_part_of_a_linux_name() {
        let mut state = ConflictDialogState::default();
        state
            .resolutions
            .insert("/x/a".into(), ConflictAction::Skip);
        assert_eq!(decision(&state, "/x/a\\b"), None);
        assert_eq!(super::parent("/x/a\\b"), "/x/");
    }
    #[test]
    fn filtered_rows_keep_original_indices_and_collapsed_descendants_are_hidden() {
        let conflicts = vec![
            conflict("root/older", 1, 10_000, 10),
            conflict("root/newer", 10_000, 1, 10),
        ];
        let mut state = ConflictDialogState {
            filter: 2,
            ..ConflictDialogState::default()
        };
        assert_eq!(filtered_indices(&conflicts, &state), vec![1]);
        state.query = "NEWER".into();
        assert_eq!(filtered_indices(&conflicts, &state), vec![1]);
        state.collapsed.insert("root".into());
        assert!(filtered_indices(&conflicts, &state).is_empty());
    }
    #[test]
    fn applying_partial_decisions_skips_unanswered_pairs_without_losing_inheritance() {
        let conflicts = vec![
            conflict("root", 1, 2, 10),
            conflict("root/child", 1, 2, 10),
            conflict("other", 1, 2, 10),
            conflict("root/explicit", 1, 2, 10),
        ];
        let mut state = ConflictDialogState::default();
        state
            .resolutions
            .insert("root".into(), ConflictAction::Replace);
        state
            .resolutions
            .insert("root/explicit".into(), ConflictAction::Skip);
        let choices = state.completed_resolutions(&conflicts);
        assert_eq!(choices["root"], ConflictAction::Replace);
        assert_eq!(choices["root/child"], ConflictAction::Replace);
        assert_eq!(choices["root/explicit"], ConflictAction::Skip);
        assert_eq!(choices["other"], ConflictAction::Skip);
        assert!(!choices.contains_key("new-conflict"));
    }
    #[test]
    fn first_advanced_choice_assigns_the_opposite_to_every_other_conflict() {
        let conflicts = vec![
            conflict("root/a", 2, 1, 10),
            conflict("root/b", 1, 2, 10),
            conflict("root/c", 1, 1, 10),
        ];
        for (first, opposite) in [
            (ConflictAction::Skip, ConflictAction::Replace),
            (ConflictAction::Replace, ConflictAction::Skip),
        ] {
            let mut state = ConflictDialogState {
                advanced: true,
                filter: 2,
                query: "a".into(),
                ..Default::default()
            };
            state.record_choice(&conflicts, 0, first);
            assert_eq!(decision(&state, "root/a"), Some(first));
            assert_eq!(decision(&state, "root/b"), Some(opposite));
            assert_eq!(decision(&state, "root/c"), Some(opposite));
            assert!(!state.automatic.contains("root/a"));
            assert!(state.automatic.contains("root/b"));
            assert!(state.automatic.contains("root/c"));
            let counts = state.counts(&conflicts);
            assert_eq!(
                (counts.replace, counts.skip),
                if first == ConflictAction::Skip {
                    (2, 1)
                } else {
                    (1, 2)
                }
            );
        }
    }
    #[test]
    fn later_choices_override_defaults_without_reinitializing_other_decisions() {
        let conflicts = vec![
            conflict("a", 1, 2, 10),
            conflict("b", 1, 2, 10),
            conflict("c", 1, 2, 10),
        ];
        let mut state = ConflictDialogState {
            advanced: true,
            ..Default::default()
        };
        state.record_choice(&conflicts, 0, ConflictAction::Skip);
        state.record_choice(&conflicts, 1, ConflictAction::Skip);
        state.record_choice(&conflicts, 0, ConflictAction::Replace);
        let counts = state.counts(&conflicts);
        assert_eq!((counts.replace, counts.skip), (2, 1));
        assert!(!state.automatic.contains("a"));
        assert!(!state.automatic.contains("b"));
        assert!(state.automatic.contains("c"));
        state.advanced = false;
        state.advanced = true;
        state.record_choice(&conflicts, 1, ConflictAction::Replace);
        let counts = state.counts(&conflicts);
        assert_eq!((counts.replace, counts.skip), (3, 0));
        assert!(state.automatic.contains("c"));
    }
    #[test]
    fn simple_choices_remain_sequential_and_existing_choices_are_preserved() {
        let conflicts = vec![
            conflict("a", 1, 2, 10),
            conflict("b", 1, 2, 10),
            conflict("c", 1, 2, 10),
        ];
        let mut state = ConflictDialogState::default();
        state.record_choice(&conflicts, 0, ConflictAction::Skip);
        assert!(decision(&state, "b").is_none());
        assert!(state.automatic.is_empty());
        state.advanced = true;
        state.record_choice(&conflicts, 1, ConflictAction::Skip);
        assert_eq!(decision(&state, "a"), Some(ConflictAction::Skip));
        assert_eq!(decision(&state, "c"), Some(ConflictAction::Replace));
        assert!(!state.automatic.contains("a"));
    }
    #[test]
    fn folder_choices_update_automatic_children_and_keep_explicit_exceptions() {
        let mut conflicts = vec![
            conflict("root", 1, 2, 10),
            conflict("root/child", 1, 2, 10),
            conflict("root/exception", 1, 2, 10),
        ];
        conflicts[0].source.is_dir = true;
        let mut state = ConflictDialogState {
            advanced: true,
            ..Default::default()
        };
        state.record_choice(&conflicts, 0, ConflictAction::Skip);
        assert_eq!(decision(&state, "root/child"), Some(ConflictAction::Skip));
        state.record_choice(&conflicts, 2, ConflictAction::Skip);
        state.record_choice(&conflicts, 0, ConflictAction::Replace);
        assert_eq!(
            decision(&state, "root/child"),
            Some(ConflictAction::Replace)
        );
        assert_eq!(
            decision(&state, "root/exception"),
            Some(ConflictAction::Skip)
        );
        state.record_choice(&conflicts, 0, ConflictAction::Skip);
        assert_eq!(decision(&state, "root/child"), Some(ConflictAction::Skip));
        assert_eq!(
            decision(&state, "root/exception"),
            Some(ConflictAction::Skip)
        );
    }
}
