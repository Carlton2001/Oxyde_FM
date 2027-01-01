use super::super::{FileOpType, FileOperation, OpStatus};
use crate::models::ConflictAction;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn failed_copy(sources: &[&str]) -> FileOperation {
    let mut resolutions = HashMap::new();
    resolutions.insert("first".to_string(), ConflictAction::Replace);
    resolutions.insert("second/inner".to_string(), ConflictAction::Skip);
    let mut op = FileOperation::new(
        FileOpType::Copy,
        sources.iter().map(PathBuf::from).collect(),
        Some("target".into()),
        Some(resolutions),
    );
    op.copy_name_suffix = "Copy".into();
    op.compression_quality = "best".into();
    op.archive_context = super::super::archives::ArchiveContext::new("secret".to_string());
    op.set_turbo(true);
    op.execution_started = true;
    op
}

#[test]
fn retry_takes_only_untouched_sources_with_their_decisions_and_settings() {
    let mut op = failed_copy(&["first", "second", "third"]);
    op.item_plan(Path::new("first"), "target/first".into(), 1, false, false);
    op.item_done(Path::new("first"));
    // An extraction or a compression renames its destination; the retry asks the original.
    op.destination = Some("target (1)".into());
    op.status = OpStatus::Error("password".into());

    let retry = op.untouched_retry().unwrap();
    assert_eq!(
        retry.sources,
        vec![PathBuf::from("second"), PathBuf::from("third")]
    );
    assert_eq!(retry.destination, Some(PathBuf::from("target")));
    let resolutions = retry.resolutions.unwrap();
    assert_eq!(resolutions.len(), 1);
    assert_eq!(resolutions["second/inner"], ConflictAction::Skip);
    assert_eq!(retry.copy_name_suffix, "Copy");
    assert_eq!(retry.compression_quality, "best");
    assert_eq!(
        retry.archive_context.get::<String>().map(String::as_str),
        Some("secret")
    );
    assert!(retry.turbo);
    assert_ne!(retry.id, op.id);
}

#[test]
fn a_retry_keeps_the_decisions_below_a_name_that_is_no_text() {
    let mut op = failed_copy(&["first"]);
    let source = crate::utils::path_text::decode("second\0D800\0FF");
    assert!(source.to_str().is_none());
    let inner = crate::utils::path_text::encode(&source.join("inner"));
    op.resolutions = Some(HashMap::from([(inner.clone(), ConflictAction::Skip)]));
    let retry = op.again(vec![source]);
    assert_eq!(retry.resolutions.unwrap()[&inner], ConflictAction::Skip);
}

#[test]
fn a_retry_keeps_the_decisions_above_and_below_what_remains() {
    let paths = [
        "a", "a/b", "a/b/c", "a/bc", "a-", "b", "b/a", "B", "c/d/e", "c/d", "c",
    ];
    for remaining in 1..1 << paths.len() {
        let chosen = |index: &usize| remaining & (1 << index) != 0;
        let sources: Vec<PathBuf> = (0..paths.len())
            .filter(chosen)
            .map(|index| paths[index].into())
            .collect();
        let mut op = failed_copy(&["first"]);
        let decisions = paths.map(|path| (path.to_string(), ConflictAction::Skip));
        op.resolutions = Some(HashMap::from(decisions));
        let kept = op.again(sources.clone()).resolutions.unwrap();
        for path in paths {
            let concerns =
                |source: &PathBuf| Path::new(path).starts_with(source) || source.starts_with(path);
            let expected = sources.iter().any(concerns);
            assert_eq!(kept.contains_key(path), expected, "{path} of {sources:?}");
        }
    }
}

#[test]
fn a_retry_of_thousands_of_files_is_prepared_at_once() {
    let name = |kind: &str, index: usize| format!("phone/DCIM/Camera/{kind}-{index}.jpg");
    let mut op = failed_copy(&["phone/DCIM"]);
    op.op_type = FileOpType::Copy;
    op.status = OpStatus::Error("gone".into());
    op.left_out.gone = true;
    op.left_out.files = (0..20_000)
        .map(|index| (name("left", index).into(), "DCIM/Camera".into()))
        .collect();
    op.left_out.settled = (0..10_000)
        .map(|index| name("left", index).into())
        .collect();
    let skipped = (0..20_000).map(|index| (name("done", index), ConflictAction::Skip));
    op.resolutions = Some(skipped.collect());
    let started = std::time::Instant::now();
    let retry = op.left_out_retry().unwrap();
    println!("prepared in {:?}", started.elapsed());
    // Minutes when each was compared with each.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(retry.sources.len(), 10_000);
    assert!(retry.resolutions.unwrap().is_empty());
}

#[test]
fn retry_is_refused_while_a_source_may_hold_part_of_the_work() {
    let mut op = failed_copy(&["first", "second"]);
    op.item_plan(Path::new("first"), "target/first".into(), 2, false, false);
    op.item_done(Path::new("first/a"));
    op.status = OpStatus::Error("password".into());
    assert!(op.untouched_retry().is_none());

    let mut running = failed_copy(&["first"]);
    running.status = OpStatus::Running;
    assert!(running.untouched_retry().is_none());
}

#[test]
fn archive_transfer_is_retried_whole_only_before_it_wrote_anything() {
    let mut op = failed_copy(&["archive.zip/a", "archive.zip/b"]);
    op.item_tracking_atomic = true;
    op.status = OpStatus::Error("password".into());
    assert_eq!(op.untouched_retry().unwrap().sources.len(), 2);

    op.item_started(Path::new("archive.zip/a"));
    assert!(op.untouched_retry().is_none());
}

#[test]
fn what_a_drag_out_writes_is_never_offered_again() {
    let folders = HashMap::from([(PathBuf::from("first"), PathBuf::from("0"))]);
    let mut op = failed_copy(&["first", "second"]).for_drag(folders);
    assert!(!op.retried());
    op.status = OpStatus::Error("password".into());
    assert!(op.untouched_retry().is_none());
    assert!(op.left_out_retry().is_none());
}
