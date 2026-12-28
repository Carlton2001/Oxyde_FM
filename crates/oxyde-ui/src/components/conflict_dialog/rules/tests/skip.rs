use super::actionable_transfer_paths;
use oxyde_platform_api::models::ConflictAction::{KeepBoth, Replace, Skip};
use std::collections::HashMap;

#[test]
fn ignoring_every_source_does_not_queue_an_empty_successful_transfer() {
    let choices = HashMap::from([("a".into(), Skip), ("b".into(), Skip)]);
    assert!(actionable_transfer_paths(vec!["a".into(), "b".into()], &choices).is_empty());
}

#[test]
fn ignoring_conflicts_still_transfers_non_conflicting_sources() {
    let choices = HashMap::from([("a".into(), Skip), ("b".into(), Replace)]);
    assert_eq!(
        actionable_transfer_paths(vec!["a".into(), "b".into(), "c".into()], &choices),
        vec!["b", "c"]
    );
}

#[test]
fn a_skipped_folder_is_opened_for_what_goes_from_it() {
    let separator = std::path::MAIN_SEPARATOR;
    let below = |name: &str| name.replace('/', &separator.to_string());
    let choices = HashMap::from([
        (below("d"), Skip),
        (below("d/sub"), Skip),
        (below("d/sub/a"), KeepBoth),
        (below("d2"), Skip),
        (below("d2/a"), Skip),
        ("mtp://Phone/Interne/DCIM".into(), Skip),
        ("mtp://Phone/Interne/DCIM/a.jpg".into(), Replace),
    ]);
    let paths = ["d", "d2", "mtp://Phone/Interne/DCIM"].map(String::from);
    assert_eq!(
        actionable_transfer_paths(paths.to_vec(), &choices),
        ["d", "mtp://Phone/Interne/DCIM"]
    );
}

#[test]
fn skipped_child_does_not_discard_an_entire_directory() {
    let choices = HashMap::from([("directory/child".into(), Skip)]);
    assert_eq!(
        actionable_transfer_paths(vec!["directory".into()], &choices),
        vec!["directory"]
    );
}
