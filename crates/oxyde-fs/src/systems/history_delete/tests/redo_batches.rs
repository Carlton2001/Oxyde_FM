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
