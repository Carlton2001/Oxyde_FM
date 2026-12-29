use super::*;
use std::fs;

/// The deletion of `names`, their files kept aside so that each has its identity.
fn deletion(folder: &Path, names: &[&str]) -> TransactionDetails {
    let aside = folder.join("aside");
    fs::create_dir(&aside).unwrap();
    let entries: Vec<_> = names
        .iter()
        .map(|name| {
            let gone = aside.join(name);
            fs::write(&gone, name).unwrap();
            let proof = HistoryFileIdentity::from_file(&File::open(&gone).unwrap()).unwrap();
            HistoryDeletedItem::new(
                folder.join(name).to_string_lossy().into_owned(),
                Some(proof),
            )
        })
        .collect();
    TransactionDetails {
        paths: entries.iter().map(|entry| entry.path.clone()).collect(),
        deleted_items: Some(entries),
        ..Default::default()
    }
}

#[test]
fn an_undo_asks_for_the_first_item_the_user_may_not_put_back() {
    let temp = tempfile::tempdir().unwrap();
    let details = deletion(temp.path(), &["a", "b"]);
    let refused = |change: ProtectedChange<'_>| matches!(change, ProtectedChange::AddFile { folder } if folder == temp.path());
    assert_eq!(
        closed(&details, &refused).unwrap(),
        Some(temp.path().join("a"))
    );
    // Back since an Undo stopped midway.
    details.deleted_items.as_ref().unwrap()[0].set_restored(true);
    fs::write(temp.path().join("a"), b"back").unwrap();
    assert_eq!(
        closed(&details, &refused).unwrap(),
        Some(temp.path().join("b"))
    );
    assert_eq!(closed(&details, &|_| false).unwrap(), None);
}

#[test]
fn nothing_is_asked_when_a_name_is_taken() {
    let temp = tempfile::tempdir().unwrap();
    let details = deletion(temp.path(), &["a", "b"]);
    fs::write(temp.path().join("b"), b"another").unwrap();
    let error = closed(&details, &|_| true).unwrap_err().to_string();
    let issue = TrashRestoreFailure::from_message(&error).unwrap();
    assert_eq!(issue, TrashRestoreIssue::Conflict);
    assert_eq!(fs::read(temp.path().join("b")).unwrap(), b"another");
}

#[test]
fn an_item_put_back_without_an_answer_is_no_conflict() {
    let temp = tempfile::tempdir().unwrap();
    let details = deletion(temp.path(), &["a", "b"]);
    fs::rename(temp.path().join("aside/a"), temp.path().join("a")).unwrap();
    let next = closed(&details, &|_| true).unwrap();
    assert_eq!(next, Some(temp.path().join("b")));
}
