use super::*;
use crate::commands::ops::undo_last_action;
use crate::systems::archive_workspace::ArchiveWorkspace;
use crate::systems::file_ops::{ItemOutcome, OperationItems};
use std::path::Path;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// `bundle.zip` with `note.txt`, `docs/a.txt` and `docs/sub/b.txt`, in a folder of its own.
fn bundle(root: &Path) -> PathBuf {
    let seed = root.join("seed");
    write(&seed.join("note.txt"), "archived note");
    write(&seed.join("docs/a.txt"), "archived a");
    write(&seed.join("docs/sub/b.txt"), "archived b");
    let archive = root.join("bundle.zip");
    FileOperationManager::perform_compress(
        &operation(),
        vec![seed.join("note.txt"), seed.join("docs")],
        Some(archive.clone()),
    )
    .unwrap();
    std::fs::remove_dir_all(seed).unwrap();
    archive
}

/// Runs the transfer as the interface queues it, each source decided as `decided` says, and
/// returns the operation, its items as the interface reads them and its history.
fn transfer(
    op_type: FileOpType,
    sources: &[PathBuf],
    destination: &Path,
    decided: &[(PathBuf, ConflictAction)],
) -> (FileOperation, OperationItems, Arc<HistoryManager>) {
    let resolutions = decided
        .iter()
        .map(|(path, action)| (path.to_string_lossy().into_owned(), *action))
        .collect();
    let history = Arc::new(HistoryManager::new());
    let operation = FileOperation::new(
        op_type,
        sources.to_vec(),
        Some(destination.to_path_buf()),
        Some(resolutions),
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let manager = FileOperationManager::new();
    let id = manager.queue_operation_on(runtime.handle(), history.clone(), operation);
    let operation = runtime.block_on(finished(&manager, &id));
    assert_eq!(operation.status, OpStatus::Completed);
    (operation, manager.operation_items(&id).unwrap(), history)
}

/// What `archive` holds, as sorted « path: content » lines.
fn held(archive: &Path) -> Vec<String> {
    fn walk(root: &Path, folder: &Path, lines: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, lines);
            } else {
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                let content = std::fs::read_to_string(&path).unwrap();
                lines.push(format!("{}: {content}", name.replace('\\', "/")));
            }
        }
    }
    let workspace = ArchiveWorkspace::open(archive.to_path_buf()).unwrap();
    let mut lines = Vec::new();
    walk(workspace.root(), workspace.root(), &mut lines);
    lines.sort();
    lines
}

#[test]
fn items_moved_into_an_archive_are_kept_with_those_it_holds() {
    let root = tempfile::tempdir().unwrap();
    let archive = bundle(root.path());
    let (note, docs) = (root.path().join("note.txt"), root.path().join("docs"));
    write(&note, "new note");
    write(&docs.join("a.txt"), "new a");
    let sources = [note.clone(), docs.clone()];
    let decided = [
        (note.clone(), ConflictAction::KeepBoth),
        (docs.clone(), ConflictAction::KeepBoth),
    ];
    let (operation, items, _) = transfer(FileOpType::Move, &sources, &archive, &decided);
    assert!(!note.exists() && !docs.exists());
    assert_eq!(
        held(&archive),
        [
            "docs (2)/a.txt: new a",
            "docs/a.txt: archived a",
            "docs/sub/b.txt: archived b",
            "note (2).txt: new note",
            "note.txt: archived note",
        ]
    );
    // What the interface selects in the archive.
    let destinations = items.destinations;
    assert_eq!(destinations[&note], archive.join("note (2).txt"));
    assert_eq!(destinations[&docs], archive.join("docs (2)"));
    assert_eq!(operation.item_outcomes[&docs], ItemOutcome::Completed);
}

#[test]
fn a_file_of_a_folder_merged_into_an_archive_is_kept_with_the_other() {
    let root = tempfile::tempdir().unwrap();
    let archive = bundle(root.path());
    let docs = root.path().join("docs");
    write(&docs.join("a.txt"), "new a");
    write(&docs.join("sub/b.txt"), "new b");
    let decided = [
        (docs.clone(), ConflictAction::Replace),
        (docs.join("a.txt"), ConflictAction::KeepBoth),
        (docs.join("sub"), ConflictAction::Replace),
        (docs.join("sub").join("b.txt"), ConflictAction::Skip),
    ];
    let sources = [docs.clone()];
    let (operation, ..) = transfer(FileOpType::Copy, &sources, &archive, &decided);
    assert_eq!(
        held(&archive),
        [
            "docs/a (2).txt: new a",
            "docs/a.txt: archived a",
            "docs/sub/b.txt: archived b",
            "note.txt: archived note",
        ]
    );
    // One of its files was skipped.
    assert_eq!(operation.item_outcomes[&docs], ItemOutcome::Partial);
}

#[test]
fn items_copied_out_of_an_archive_are_kept_with_those_of_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let archive = bundle(root.path());
    let output = root.path().join("output");
    write(&output.join("note.txt"), "mine");
    write(&output.join("docs/a.txt"), "mine");
    let (note, docs) = (archive.join("note.txt"), archive.join("docs"));
    let decided = [
        (note.clone(), ConflictAction::KeepBoth),
        (docs.clone(), ConflictAction::KeepBoth),
    ];
    let sources = [note.clone(), docs.clone()];
    let (operation, items, history) = transfer(FileOpType::Copy, &sources, &output, &decided);
    let read = |name: &str| std::fs::read_to_string(output.join(name)).unwrap();
    assert_eq!(read("note.txt"), "mine");
    assert_eq!(read("note (2).txt"), "archived note");
    assert_eq!(read("docs/a.txt"), "mine");
    assert_eq!(read("docs (2)/a.txt"), "archived a");
    assert_eq!(read("docs (2)/sub/b.txt"), "archived b");
    let destinations = items.destinations;
    assert_eq!(destinations.len(), 2);
    assert_eq!(destinations[&note], output.join("note (2).txt"));
    assert_eq!(destinations[&docs], output.join("docs (2)"));
    for source in [&note, &docs] {
        assert_eq!(operation.item_outcomes[source], ItemOutcome::Completed);
    }

    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(undo_last_action(&history))
        .unwrap();
    assert_eq!(read("note.txt"), "mine");
    assert_eq!(read("docs/a.txt"), "mine");
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
}
