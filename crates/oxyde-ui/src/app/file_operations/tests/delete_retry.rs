use super::*;
use crate::platform::AdministratorError;
use oxyde_fs::systems::file_ops::{FileOpType, ItemOutcome};

#[::core::prelude::v1::test]
fn a_deletion_refused_to_the_administrator_too_is_not_offered_again() {
    let temp = tempfile::tempdir().unwrap();
    let item = temp.path().join("item");
    std::fs::write(&item, b"kept").unwrap();
    let retry = |error: String| {
        let outcomes = [(item.clone(), ItemOutcome::Failed)].into_iter().collect();
        delete_retry(outcomes, &FileOpType::Delete, &error)
    };
    assert!(retry("in use".into()).is_some());
    assert!(retry(AdministratorError::Unavailable("policy".into()).to_string()).is_some());
    assert!(retry(AdministratorError::Refused("policy".into()).to_string()).is_none());
}
