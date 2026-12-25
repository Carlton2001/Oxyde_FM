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
fn a_flush_left_to_the_caller_is_told_once_and_can_be_taken_back() {
    let first = defer();
    assert!(!first.left());
    leave();
    assert!(first.left());
    assert!(take_back());
    assert!(!first.left());
    assert!(!take_back());
    leave();
    drop(first);
    // Not carried over to the next file.
    assert!(!defer().left());
}

// Windows identifies volumes through the installed platform: `windows_copy_flush` tests it.
#[cfg(unix)]
#[test]
fn pending_volumes_flush_once_through_their_last_file_and_are_then_forgotten() {
    let root = tempfile::tempdir().unwrap();
    let pending = Pending::default();
    for (name, length) in [("a", 1), ("b", 2)] {
        let file = File::create_new(root.path().join(name)).unwrap();
        file.set_len(length).unwrap();
        pending.record(&file).unwrap();
    }
    assert_eq!(pending.volumes.lock().unwrap().len(), 1);
    let flushed = std::cell::RefCell::new(Vec::new());
    pending
        .flush_volumes(|file| {
            flushed.borrow_mut().push(file.metadata()?.len());
            Ok(())
        })
        .unwrap();
    assert_eq!(*flushed.borrow(), [2]);
    assert!(pending.volumes.lock().unwrap().is_empty());
    assert!(pending.since.lock().unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn a_failed_flush_is_reported() {
    let root = tempfile::tempdir().unwrap();
    let pending = Pending::default();
    pending
        .record(&File::create_new(root.path().join("a")).unwrap())
        .unwrap();
    assert!(pending
        .flush_volumes(|_| Err(io::Error::other("device gone")))
        .is_err());
}
