use super::super::{FileOpType, OpStatus};
use super::*;
use crate::models::error::LastCopyRefusal;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Allows the first time it is asked, refuses then. The last value is what else began.
fn once() -> (EffectCheck, Arc<AtomicUsize>, Arc<AtomicU64>) {
    let (asked, others) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicU64::new(0)));
    let (count, began) = (asked.clone(), others.clone());
    let check = EffectCheck::new(
        move || match count.fetch_add(1, Ordering::Relaxed) {
            0 => Ok(()),
            _ => Err(LastCopyRefusal::NoAnswer.to_string()),
        },
        move || began.load(Ordering::Relaxed),
    );
    (check, asked, others)
}

#[test]
fn an_answer_holds_until_a_pause_and_a_refusal_for_good() {
    let (check, asked, _) = once();
    let second = Duration::from_secs(1);
    assert_eq!(check.refusal(), None);
    for _ in 0..3 {
        assert_eq!(check.answer(Duration::ZERO), Ok(()));
    }
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    let refusal = check.answer(second).unwrap_err();
    assert_eq!(check.answer(second * 2), Err(refusal.clone()));
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    assert_eq!(check.refusal(), Some(refusal));
    // Something else began meanwhile.
    let (check, _, others) = once();
    assert_eq!(check.answer(Duration::ZERO), Ok(()));
    others.store(1, Ordering::Relaxed);
    assert!(check.answer(Duration::ZERO).is_err());
    // Old, it is asked again.
    let (check, _, _) = once();
    assert_eq!(check.answer(Duration::ZERO), Ok(()));
    let Some(old) = Instant::now().checked_sub(HOLDS) else {
        return;
    };
    check.last.lock().unwrap().as_mut().unwrap().asked = old;
    assert!(check.answer(Duration::ZERO).is_err());
}

#[test]
fn a_deletion_refused_after_a_pause_deletes_nothing_more() {
    let folder = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..20).map(|i| folder.path().join(i.to_string())).collect();
    for path in &paths {
        std::fs::write(path, b"data").unwrap();
    }
    for (op_type, turbo) in [
        (FileOpType::Delete, false),
        (FileOpType::Delete, true),
        (FileOpType::Trash, false),
    ] {
        let (check, _, _) = once();
        let mut operation = FileOperation::new(op_type.clone(), paths.clone(), None, None)
            .checked_before_effects(check);
        operation.set_turbo(turbo);
        let op = Arc::new(Mutex::new(operation));
        FileOperationManager::allowed(&op).unwrap();
        // As it resumes.
        op.lock().unwrap().paused_total = Duration::from_secs(1);
        let result = match op_type {
            FileOpType::Trash => FileOperationManager::perform_trash(&op, paths.clone()),
            _ => FileOperationManager::perform_delete(&op, paths.clone()),
        };
        let refusal = FileOperationManager::refused(&op).unwrap();
        assert_eq!(result, Err(refusal.clone()));
        assert!(paths.iter().all(|path| path.exists()));
        // Told even where refusing stopped the operation as the user would.
        let mut operation = op.lock().unwrap();
        operation.cancel_flag.store(true, Ordering::Relaxed);
        FileOperationManager::finish_status(&mut operation, OpStatus::Error(refusal.clone()));
        assert_eq!(operation.status, OpStatus::Error(refusal));
    }
}

/// Refuses from the `count`th time it is asked, something else beginning each time.
fn from_the(count: usize) -> EffectCheck {
    let (asked, began) = (AtomicUsize::new(1), AtomicU64::new(0));
    EffectCheck::new(
        move || match asked.fetch_add(1, Ordering::Relaxed) < count {
            true => Ok(()),
            false => Err(LastCopyRefusal::NoAnswer.to_string()),
        },
        move || began.fetch_add(1, Ordering::Relaxed),
    )
}

#[test]
fn a_deletion_refused_within_an_item_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("file");
    std::fs::write(&path, b"data").unwrap();
    for (op_type, turbo) in [
        (FileOpType::Delete, false),
        (FileOpType::Delete, true),
        (FileOpType::Trash, false),
    ] {
        // Allowed as the item begins: what asks next is the checkpoint before its effect.
        if op_type == FileOpType::Trash && !cfg!(target_os = "windows") {
            continue;
        }
        let mut operation = FileOperation::new(op_type.clone(), vec![path.clone()], None, None)
            .checked_before_effects(from_the(2));
        operation.set_turbo(turbo);
        let op = Arc::new(Mutex::new(operation));
        let result = match op_type {
            FileOpType::Trash => FileOperationManager::perform_trash(&op, vec![path.clone()]),
            _ => FileOperationManager::perform_delete(&op, vec![path.clone()]),
        };
        assert!(result.is_err());
        let refusal = FileOperationManager::refused(&op).unwrap();
        assert!(LastCopyRefusal::from_message(&refusal).is_some());
        assert!(path.exists(), "{op_type:?}");
    }
}
