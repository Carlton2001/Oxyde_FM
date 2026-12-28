//! What the list announces is what the transfer does, on folders of the disk.
use super::super::ConflictDialogState;
use super::{kept_with, outcome, Counts};
use oxyde_fs::commands::ops::check_conflicts;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use oxyde_platform_api::models::ConflictAction::{self, KeepBoth, Replace, Skip};
use oxyde_platform_api::models::ConflictEntry;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Each folder of `from` holds a file that `to` lacks. `m` and `n` are a file on one side
/// and a folder on the other.
const FROM: [&str; 13] = [
    "d/a",
    "d/b",
    "d/free",
    "d/sub/a",
    "d/sub/deep/a",
    "d/sub/deep/free",
    "d/sub/free",
    "d/z/a",
    "d/z/free",
    "e",
    "m",
    "n/free",
    "seul",
];
const TO: [&str; 8] = [
    "d/a",
    "d/b",
    "d/sub/a",
    "d/sub/deep/a",
    "d/z/a",
    "e",
    "m/x",
    "n",
];

struct Transfer {
    root: tempfile::TempDir,
    conflicts: Vec<ConflictEntry>,
}

impl Transfer {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for (side, items, content) in [("from", &FROM[..], "new"), ("to", &TO[..], "old")] {
            for item in items {
                let path = below(&root.path().join(side), item);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, content).unwrap();
            }
        }
        let mut transfer = Self {
            root,
            conflicts: Vec::new(),
        };
        let to = transfer.side("to").to_string_lossy().into_owned();
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        let check = check_conflicts(transfer.sources(), to);
        transfer.conflicts = runtime.unwrap().block_on(check).unwrap();
        transfer
    }

    fn side(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn sources(&self) -> Vec<String> {
        let from = self.side("from");
        ["d", "e", "m", "n", "seul"]
            .map(|name| from.join(name).to_string_lossy().into_owned())
            .into()
    }

    fn run(&self, state: &ConflictDialogState, is_move: bool) {
        let (paths, decided) = state.decided(self.sources(), &self.conflicts);
        let paths: Vec<_> = paths.into_iter().map(PathBuf::from).collect();
        let kind = match is_move {
            true => FileOpType::Move,
            false => FileOpType::Copy,
        };
        let to = Some(self.side("to"));
        let op = FileOperation::new(kind, paths.clone(), to.clone(), Some(decided.clone()));
        let op = Arc::new(Mutex::new(op));
        FileOperationManager::perform_copy(&op, paths, to, is_move, Some(decided)).unwrap();
    }

    /// What became of the item `name` of `from`, whose folder went to `folder`.
    fn became(&self, name: &str, folder: &Path) -> ConflictAction {
        let place = folder.join(name);
        let arrived = |place: &Path| {
            let holds = std::fs::read(place.join("free")).is_ok();
            holds || std::fs::read(place).is_ok_and(|content| content == b"new")
        };
        if arrived(&folder.join(format!("{name} (2)"))) {
            assert!(!arrived(&place));
            KeepBoth
        } else if arrived(&place) {
            Replace
        } else {
            Skip
        }
    }
}

fn below(root: &Path, name: &str) -> PathBuf {
    name.split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn compare(choices: &[(usize, ConflictAction)], is_move: bool) {
    let transfer = Transfer::new();
    let mut state = ConflictDialogState {
        advanced: true,
        ..Default::default()
    };
    for (index, action) in choices {
        state.record_choice(&transfer.conflicts, *index, *action);
    }
    transfer.run(&state, is_move);
    let (from, to) = (transfer.side("from"), transfer.side("to"));
    let mut counts = Counts::default();
    for conflict in &transfer.conflicts {
        let source = Path::new(&conflict.source.path);
        let name = source.file_name().unwrap().to_str().unwrap();
        let parent = source.parent().unwrap();
        let context = || format!("{name} in {parent:?} after {choices:?}, move: {is_move}");
        let folder = to.join(parent.strip_prefix(&from).unwrap());
        if let Some(kept) = kept_with(&state, &conflict.source.path) {
            // It went along with a folder that took another name.
            let kept = Path::new(kept);
            let place = to.join(kept.strip_prefix(&from).unwrap());
            let place = format!("{} (2)", place.display());
            let folder = Path::new(&place).join(parent.strip_prefix(kept).unwrap());
            assert_eq!(transfer.became(name, &folder), Replace, "{}", context());
            continue;
        }
        let became = transfer.became(name, &folder);
        assert_eq!(outcome(&state, conflict), Some(became), "{}", context());
        // A move leaves what is skipped, and that alone.
        let stays = match conflict.source.is_dir {
            true => source.join("free").exists(),
            false => source.exists(),
        };
        assert_eq!(stays, !is_move || became == Skip, "{}", context());
        *match became {
            Replace => &mut counts.replace,
            KeepBoth => &mut counts.keep,
            Skip => &mut counts.skip,
        } += 1;
    }
    assert_eq!(state.counts(&transfer.conflicts), counts, "{choices:?}");
    assert!(to.join("seul").exists());
}

#[test]
fn what_the_list_announces_is_what_the_transfer_does() {
    let choices: Vec<_> = (0..Transfer::new().conflicts.len())
        .flat_map(|index| [Skip, KeepBoth, Replace].map(|action| (index, action)))
        .collect();
    assert_eq!(choices.len(), 3 * 12);
    for (turn, first) in choices.iter().enumerate() {
        compare(&[*first], turn % 2 == 0);
        // Then two others, far enough in the list to come from other folders.
        let next = |step: usize| choices[(turn * 5 + step) % choices.len()];
        compare(&[*first, next(7), next(20)], turn % 2 == 1);
    }
}
