//! Items whose name Win32 reads without its final dot, beside the one of that other name.
use super::*;
use crate::utils::path_security::literal;

fn write(path: &Path, content: &str) {
    fs::write(literal(path), content).unwrap();
}

fn content(path: &Path) -> String {
    fs::read_to_string(literal(path)).unwrap_or_default()
}

#[::core::prelude::v1::test]
fn an_item_is_transferred_without_its_twin() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let moved = kind == FileOpType::Move;
        for folder in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let target = root.path().join("target");
            fs::create_dir(&target).unwrap();
            let place = |parent: &Path, name: &str| match folder {
                true => parent.join(name).join("page"),
                false => parent.join(name),
            };
            let plant = |parent: &Path, name: &str, text: &str| {
                if folder {
                    fs::create_dir(literal(&parent.join(name))).unwrap();
                }
                write(&place(parent, name), text);
            };
            plant(root.path(), "notes.", "chosen");
            plant(root.path(), "notes", "neighbour");
            plant(&target, "notes", "already there");
            let held = |source: &str, arrived: &str| {
                assert_eq!(content(&place(root.path(), "notes.")), source);
                assert_eq!(content(&place(&target, "notes.")), arrived);
                assert_eq!(content(&place(&target, "notes")), "already there");
            };
            let left = if moved { "" } else { "chosen" };
            let source = root.path().join("notes.");
            let transfer = Transfer::run(kind.clone(), vec![source], &target).completed();
            held(left, "chosen");
            let twin = root.path().join("notes");
            assert_eq!(content(&place(root.path(), "notes")), "neighbour");
            if moved {
                // Undo takes the twin for the item already back, and refuses.
                fs::rename(&twin, root.path().join("apart")).unwrap();
                transfer.undo();
                held("chosen", "");
                transfer.redo();
                held("", "chosen");
            }
        }
    }
}

#[::core::prelude::v1::test]
fn an_item_replaces_its_own_name_alone() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let root = tempfile::tempdir().unwrap();
        let (source, target) = (root.path().join("notes."), root.path().join("target"));
        fs::create_dir(&target).unwrap();
        write(&source, "chosen");
        write(&target.join("notes."), "old");
        write(&target.join("notes"), "already there");
        let answers = replace(&[&source]);
        let transfer = Transfer::replacing(kind, vec![source], &target, answers);
        let done = transfer.status() == OpStatus::Completed;
        let expected = if done { "chosen" } else { "old" };
        assert_eq!(content(&target.join("notes.")), expected);
        assert_eq!(content(&target.join("notes")), "already there");
    }
}
