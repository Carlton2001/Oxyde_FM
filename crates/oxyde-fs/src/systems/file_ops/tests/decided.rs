use super::*;
use std::path::PathBuf;

fn decided(actions: &[(&str, ConflictAction)]) -> HashMap<String, ConflictAction> {
    let path = |path: &str| path.split('/').collect::<PathBuf>();
    let actions = actions.iter();
    let actions = actions.map(|(name, action)| (path_text::encode(&path(name)), *action));
    actions.collect()
}

#[test]
fn only_a_file_replaces_a_file_and_only_when_asked() {
    for (folder, existing, decision, expected) in [
        (false, None, None, Taken::Free),
        (true, None, None, Taken::Free),
        (true, Some(true), None, Taken::Merge),
        (true, Some(true), Some(Replace), Taken::Merge),
        (false, Some(false), None, Taken::Skip),
        (false, Some(false), Some(Skip), Taken::Skip),
        (false, None, Some(Skip), Taken::Skip),
        (true, None, Some(Skip), Taken::Skip),
        (false, Some(false), Some(Replace), Taken::Replace),
        (true, Some(true), Some(KeepBoth), Taken::KeepBoth),
        (false, Some(false), Some(KeepBoth), Taken::KeepBoth),
        (false, Some(true), Some(KeepBoth), Taken::KeepBoth),
        (false, None, Some(KeepBoth), Taken::Free),
        (false, Some(true), Some(Replace), Taken::Clash),
        (true, Some(false), Some(Replace), Taken::Clash),
        (true, Some(false), None, Taken::Skip),
    ] {
        let actions = decision.map(|action| decided(&[("d/a", action)]));
        let decisions = Decisions::new(actions.as_ref(), false);
        let taken = decisions.taken(&Path::new("d").join("a"), folder, existing);
        assert_eq!(taken.unwrap(), expected);
    }
}

#[test]
fn what_a_folder_holds_follows_it_but_no_file_is_replaced_with_it() {
    let actions = decided(&[
        ("d", Replace),
        ("d/sub", Skip),
        ("d/sub/b", KeepBoth),
        ("d/k", KeepBoth),
    ]);
    let path = |name: &str| name.split('/').collect::<PathBuf>();
    for retried in [false, true] {
        let decisions = Decisions::new(Some(&actions), retried);
        let taken = |name: &str, folder| decisions.taken(&path(name), folder, Some(folder));
        assert_eq!(taken("d/sub", true).unwrap(), Taken::Open);
        assert_eq!(taken("d/sub/c", false).unwrap(), Taken::Skip);
        assert_eq!(taken("d/sub/b", false).unwrap(), Taken::KeepBoth);
        assert_eq!(taken("d/k/late", false).unwrap(), Taken::KeepBoth);
        assert_eq!(taken("d/late", true).unwrap(), Taken::Merge);
        // A retry asks nothing: what came meanwhile stays.
        match taken("d/late", false) {
            Ok(taken) => assert!(retried && taken == Taken::Skip),
            Err(error) => assert!(!retried && error.to_string() == DESTINATION_CHANGED),
        }
        assert!(decisions.whole(&path("d/k")) && decisions.whole(&path("e")));
        assert!(!decisions.whole(&path("d")) && !decisions.whole(&path("d/sub")));
        let settled = ["d", "d/sub/c", "d/k/late"].map(path);
        assert!(settled.iter().all(|path| decisions.settle(path)));
        assert!(!decisions.settle(&path("d/late")) && !decisions.settle(&path("e")));
        assert!(decisions.skips(&path("d/sub/c")) && !decisions.skips(&path("d/late")));
    }
}
