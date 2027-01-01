use super::*;

#[test]
fn a_marker_quoted_before_the_report_does_not_hide_it() {
    let report = ArchiveRecoveryFailure {
        completed: false,
        locations: vec!["/kept/archive.zip".into()],
        omitted: 0,
        cause: format!("cannot read {}x", ArchiveRecoveryFailure::MARKER),
    };
    let message = format!(
        "Cannot rebuild {}name.zip: {report}",
        ArchiveRecoveryFailure::MARKER
    );
    assert_eq!(ArchiveRecoveryFailure::from_message(&message), Some(report));
}

/// A copy out of an archive that left some items: the others are not remains to recover.
#[test]
fn a_copy_gone_to_its_end_without_some_items_reports_no_location() {
    let left = FilesNotGiven {
        failed: 1,
        total: 3,
        skipped: true,
        names: vec!["a".into()],
        first: "odd".into(),
        archived: Vec::new(),
        unverified: false,
    };
    let copy = |error: String| {
        scope::<(), String>(|| {
            published(Path::new("C:/destination"));
            Err(error)
        })
        .unwrap_err()
    };
    assert_eq!(copy(left.to_string()), left.to_string());
    assert!(ArchiveRecoveryFailure::from_message(&copy("odd".into())).is_some());
}

#[test]
fn what_a_stopped_copy_removed_again_is_no_remain() {
    let stopped = |gone: &str| {
        scope::<(), String>(|| {
            published(Path::new("C:/destination"));
            withdrawn(|place| Path::new(gone).starts_with(place));
            Err("Operation cancelled".into())
        })
        .unwrap_err()
    };
    assert_eq!(stopped("C:/destination/folder"), "Operation cancelled");
    assert!(ArchiveRecoveryFailure::from_message(&stopped("C:/other")).is_some());
}
