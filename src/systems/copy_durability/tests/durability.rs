use super::*;

#[test]
fn a_deferral_lasts_until_dropped_and_restores_the_previous_state() {
    assert!(!deferred());
    {
        let _outer = defer();
        assert!(deferred());
        {
            let _inner = defer();
            assert!(deferred());
        }
        assert!(deferred());
    }
    assert!(!deferred());
}

#[test]
fn pending_volumes_flush_once_and_are_then_forgotten() {
    let root = tempfile::tempdir().unwrap();
    let pending = Pending::default();
    for name in ["a", "b"] {
        let file = File::create_new(root.path().join(name)).unwrap();
        pending.record(&file).unwrap();
    }
    #[cfg(unix)]
    assert_eq!(pending.volumes.lock().unwrap().len(), 1);
    pending.flush().unwrap();
    assert!(pending.volumes.lock().unwrap().is_empty());
}
