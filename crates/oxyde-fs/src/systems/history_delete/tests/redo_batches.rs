//! The files of a deletion go back to the Recycle Bin together, each with its own receipt.
use super::*;
use crate::platform::ShellDeleteOutcome;
use std::fs;

fn restored(path: &Path) -> HistoryDeletedItem {
    let source = SelectedSource::new(path).unwrap();
    let proof = HistoryFileIdentity::from_file(&source.file).unwrap();
    let entry = HistoryDeletedItem::new(path.to_string_lossy().into_owned(), Some(proof));
    entry.set_restored(true);
    entry
}

/// Files and a folder in the order of their names: `a` and `b`, `c` the folder, `d` to `f`.
fn journal(root: &Path) -> Vec<HistoryDeletedItem> {
    fs::create_dir(root.join("c")).unwrap();
    for name in ["a", "b", "c/inside", "d", "e", "f"] {
        fs::write(root.join(name), name).unwrap();
    }
    let names = ["a", "b", "c", "d", "e", "f"];
    names.map(|name| restored(&root.join(name))).to_vec()
}

fn names(sent: &[(PathBuf, HistoryFileIdentity)]) -> String {
    sent.iter()
        .map(|(path, _)| path.file_name().unwrap().to_str().unwrap())
        .collect()
}

fn gone(path: &Path) -> ShellDeleteOutcome {
    fs::rename(path, path.with_extension("recycled")).unwrap();
    ShellDeleteOutcome::from_result(Ok(()))
}

#[test]
fn files_go_together_and_a_folder_alone() {
    let root = tempfile::tempdir().unwrap();
    let journal = journal(root.path());
    let mut batches = Vec::new();
    redo_batches(&journal, 2, &mut |sent| {
        batches.push(names(sent));
        sent.iter().map(|(path, _)| gone(path)).collect()
    })
    .unwrap();
    assert_eq!(batches, ["ab", "c", "de", "f"]);
    assert!(journal.iter().all(|entry| !entry.is_restored()));
}

#[test]
fn a_name_that_is_not_unicode_is_recorded_and_found_again() {
    use std::os::windows::ffi::OsStringExt;
    let root = tempfile::tempdir().unwrap();
    let named = |unit: u16| {
        let units: Vec<_> = "caf".encode_utf16().chain([unit]).collect();
        root.path().join(std::ffi::OsString::from_wide(&units))
    };
    // The name the first one is shown with is that of another file.
    let (path, shown, saved) = (named(0xD800), named(0xFFFD), root.path().join("saved"));
    fs::write(&path, b"mine").unwrap();
    fs::write(&shown, b"another").unwrap();
    let recycled = recycle_with(&path, &mut |path| Ok(fs::rename(path, &saved)?)).unwrap();
    assert_eq!(decode(&recycled.path), path);
    let journal = [recycled];
    let details = TransactionDetails {
        paths: vec![journal[0].path.clone()],
        deleted_items: Some(journal.to_vec()),
        ..Default::default()
    };
    assert_eq!(closed(&details, &|_| true).unwrap(), Some(path.clone()));
    fs::rename(&saved, &path).unwrap();
    journal[0].set_restored(true);
    redo_batches(&journal, 256, &mut |sent| {
        assert_eq!(sent[0].0, path);
        vec![gone(&sent[0].0)]
    })
    .unwrap();
    assert!(!path.exists() && !journal[0].is_restored());
    assert_eq!(fs::read(&shown).unwrap(), b"another");
    fs::write(&path, b"replacement").unwrap();
    journal[0].set_restored(true);
    let error = redo(&details).unwrap_err().to_string();
    assert!(error.ends_with("caf\u{FFFD}"), "{error:?}");
    assert_eq!(fs::read(&path).unwrap(), b"replacement");
}

#[test]
fn a_failure_keeps_the_receipts_of_its_batch_and_the_next_redo_sends_the_others() {
    let root = tempfile::tempdir().unwrap();
    let journal = journal(root.path());
    let mut batches = Vec::new();
    let error = redo_batches(&journal, 256, &mut |sent| {
        batches.push(names(sent));
        let refused = |name: &str| ShellDeleteOutcome::from_result(Err(format!("{name} refused")));
        sent.iter()
            .map(
                |(path, _)| match path.file_name().unwrap().to_str().unwrap() {
                    name @ ("d" | "f") => refused(name),
                    _ => gone(path),
                },
            )
            .collect()
    })
    .unwrap_err();
    assert!(error.to_string().contains("d refused"), "{error}");
    assert_eq!(batches, ["ab", "c", "def"]);
    let left = |journal: &[HistoryDeletedItem]| -> Vec<bool> {
        journal
            .iter()
            .map(HistoryDeletedItem::is_restored)
            .collect()
    };
    assert_eq!(left(&journal), [false, false, false, true, false, true]);
    // A receipt that never came leaves its file to the next Redo too.
    let error = redo_batches(&journal, 256, &mut |sent| vec![gone(&sent[0].0)]).unwrap_err();
    assert!(error.to_string().contains("Missing completion receipt"));
    assert_eq!(left(&journal), [false, false, false, false, false, true]);
    redo_batches(&journal, 256, &mut |sent| {
        assert_eq!(names(sent), "f");
        vec![gone(&sent[0].0)]
    })
    .unwrap();
}

#[test]
fn a_replaced_file_stops_the_redo_before_any_file_goes() {
    let root = tempfile::tempdir().unwrap();
    let journal = journal(root.path());
    fs::rename(root.path().join("f"), root.path().join("saved")).unwrap();
    fs::write(root.path().join("f"), "f").unwrap();
    let error = redo_batches(&journal, 256, &mut |_| panic!("nothing may go")).unwrap_err();
    assert_eq!(
        HistoryDeleteFailure::from_message(&error.to_string()),
        Some(true)
    );
}

#[test]
fn the_folder_of_earlier_files_is_free_when_it_goes() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    for name in ["a", "b"] {
        fs::write(folder.join(name), name).unwrap();
    }
    let journal = [folder.join("a"), folder.join("b"), folder].map(|path| restored(&path));
    redo_batches(&journal, 256, &mut |sent| {
        sent.iter().map(|(path, _)| gone(path)).collect()
    })
    .unwrap();
}

#[test]
#[ignore = "sends one generated fixture to the native Windows Recycle Bin and restores it"]
fn native_undo_and_redo_of_a_name_that_is_not_unicode() {
    use crate::commands::ops::list_trash;
    use std::os::windows::ffi::OsStringExt;
    /// Takes the fixture out of the bin, should the test fail meanwhile.
    struct Cleaned(PathBuf);
    impl Drop for Cleaned {
        fn drop(&mut self) {
            for entry in list_trash().unwrap_or_default() {
                let content = PathBuf::from(&entry.path);
                if crate::platform::platform()
                    .trash_original_path(&content)
                    .as_ref()
                    == Some(&self.0)
                {
                    let record = content.to_string_lossy().replacen("\\$R", "\\$I", 1);
                    let _ = fs::remove_file(&content);
                    let _ = fs::remove_file(record);
                }
            }
        }
    }
    let root = tempfile::tempdir().unwrap();
    let units: Vec<_> = "caf".encode_utf16().chain([0xD800]).collect();
    let file = root.path().join(std::ffi::OsString::from_wide(&units));
    fs::write(&file, b"fixture").unwrap();
    let _cleaned = Cleaned(file.clone());
    let mut recycled = None;
    PreparedDelete::new(&file)
        .unwrap()
        .recycle_controlled(
            crate::platform::ShellDeleteControl {
                cancel: Default::default(),
                pause: Default::default(),
                turbo: Default::default(),
                allowed: None,
            },
            &mut |entry| recycled = Some(entry),
        )
        .unwrap();
    assert!(!file.exists());
    let recycled = recycled.unwrap();
    let details = TransactionDetails {
        paths: vec![recycled.path.clone()],
        deleted_items: Some(vec![recycled]),
        ..Default::default()
    };
    for _ in 0..2 {
        undo(&details).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"fixture");
        redo(&details).unwrap();
        assert!(!file.exists());
    }
    undo(&details).unwrap();
}
