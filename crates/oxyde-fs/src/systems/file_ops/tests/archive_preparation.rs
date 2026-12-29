use super::*;

#[test]
fn late_cancellation_preserves_publication_and_recovery_status() {
    let mut op = FileOperation::new(FileOpType::Extract, vec![], None, None);
    op.cancel_flag.store(true, Ordering::Relaxed);
    FileOperationManager::finish_status(&mut op, OpStatus::Completed);
    assert_eq!(op.status, OpStatus::Cancelled);
    op.archive_publication_finished = true;
    FileOperationManager::finish_status(&mut op, OpStatus::Completed);
    assert_eq!(op.status, OpStatus::Completed);
    let recovery = OpStatus::Error(
        crate::models::error::ArchiveRecoveryFailure {
            completed: false,
            locations: vec!["C:/published.zip".into()],
            omitted: 0,
            cause: "cancelled".into(),
        }
        .to_string(),
    );
    FileOperationManager::finish_status(&mut op, recovery.clone());
    assert_eq!(op.status, recovery);
    // Published, then told what it went without.
    op.archived_left = vec![("link".into(), crate::models::error::MemberLeft::Outside)];
    let left = OpStatus::Error(op.without_left_out().unwrap_err());
    FileOperationManager::finish_status(&mut op, left.clone());
    assert_eq!(op.status, left);
    FileOperationManager::finish_status(
        &mut op,
        OpStatus::Error("cancelled before publication".into()),
    );
    assert_eq!(op.status, OpStatus::Cancelled);
}
