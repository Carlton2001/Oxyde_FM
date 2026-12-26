use super::*;

#[test]
fn the_least_advanced_stage_shows_until_its_last_worker_leaves() {
    let stages = Arc::new(CopyStages::default());
    assert_eq!(stages.stage(), None);
    let removing = stages.enter(CopyStage::RemovingSource);
    let first = stages.enter(CopyStage::Verifying);
    let second = stages.enter(CopyStage::Verifying);
    assert_eq!(stages.stage(), Some(CopyStage::Verifying));
    let writing = stages.enter(CopyStage::Writing);
    assert_eq!(stages.stage(), Some(CopyStage::Writing));
    drop(writing);
    drop(first);
    assert_eq!(stages.stage(), Some(CopyStage::Verifying));
    drop(second);
    assert_eq!(stages.stage(), Some(CopyStage::RemovingSource));
    drop(removing);
    assert_eq!(stages.stage(), None);
}

#[test]
fn a_thread_reports_to_its_scope_and_nothing_without_one() {
    let stages = Arc::new(CopyStages::default());
    verified(10);
    let guard = enter(CopyStage::Writing);
    assert_eq!(stages.stage(), None);
    drop(guard);
    {
        let _scope = Scope::enter(Some(stages.clone()));
        verified(10);
        let _writing = enter(CopyStage::Writing);
        assert_eq!(stages.stage(), Some(CopyStage::Writing));
        assert!(Arc::ptr_eq(&current().unwrap(), &stages));
        {
            let _inner = Scope::enter(None);
            verified(100);
            assert!(current().is_none());
        }
        verified(5);
    }
    assert!(current().is_none());
    assert_eq!(stages.stage(), None);
    assert_eq!(stages.verified(), 15);
}

#[test]
fn verified_bytes_counted_twice_are_withdrawn_and_reset_with_the_run() {
    let stages = CopyStages::default();
    stages.add_verified(40);
    stages.remove_verified(15);
    assert_eq!(stages.verified(), 25);
    stages.remove_verified(100);
    assert_eq!(stages.verified(), 0);
    stages.add_verified(7);
    assert!(stages.compared());
    stages.read_back_alone();
    assert!(!stages.compared());
    stages.reset();
    assert_eq!(stages.verified(), 0);
    assert!(stages.compared());
}
