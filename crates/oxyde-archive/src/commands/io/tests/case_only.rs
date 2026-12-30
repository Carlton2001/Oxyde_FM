use crate::systems::item_rename::rename_captured_with_checkpoint;
use std::path::Path;
use std::{
    fs,
    sync::{atomic::AtomicBool, Arc},
};

fn leaf_exists_exactly(path: &Path) -> bool {
    fs::read_dir(path.parent().unwrap())
        .unwrap()
        .any(|entry| entry.unwrap().file_name() == path.file_name().unwrap())
}

#[test]
fn public_case_only_rename_preserves_files_directories_and_unicode() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for directory in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("été.txt");
        let new = temp.path().join("ÉTÉ.TXT");
        if directory {
            fs::create_dir(&old).unwrap();
            fs::write(old.join("child"), b"selected").unwrap();
        } else {
            fs::write(&old, b"selected").unwrap();
        }
        let proof = runtime
            .block_on(crate::commands::io::rename_item_controlled_with_identity(
                old.to_string_lossy().into_owned(),
                new.to_string_lossy().into_owned(),
                "normal".into(),
                Arc::new(AtomicBool::new(false)),
            ))
            .unwrap()
            .expect("successful rename must retain its identity proof");
        assert!(leaf_exists_exactly(&new));
        assert!(!leaf_exists_exactly(&old));
        assert_eq!(
            fs::read(if directory {
                new.join("child")
            } else {
                new.clone()
            })
            .unwrap(),
            b"selected"
        );
        rename_captured_with_checkpoint(&new, &old, Some(proof), &mut || Ok(())).unwrap();
        assert!(leaf_exists_exactly(&old));
        assert!(!leaf_exists_exactly(&new));
        rename_captured_with_checkpoint(&old, &new, Some(proof), &mut || Ok(())).unwrap();
        assert!(leaf_exists_exactly(&new));
    }
}

#[test]
fn case_only_rename_uses_the_same_undo_redo_commands_as_ordinary_renames() {
    use crate::models::{HistoryManager, Transaction, TransactionDetails, TransactionType};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for directory in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("photo");
        let new = root.path().join("Photo");
        if directory {
            fs::create_dir(&old).unwrap();
            fs::write(old.join("child"), b"selected").unwrap();
        } else {
            fs::write(&old, b"selected").unwrap();
        }
        let proof = runtime
            .block_on(crate::commands::io::rename_item_controlled_with_identity(
                old.to_string_lossy().into_owned(),
                new.to_string_lossy().into_owned(),
                "normal".into(),
                Arc::new(AtomicBool::new(false)),
            ))
            .unwrap();
        let history = HistoryManager::new();
        history.push(Transaction::new(
            TransactionType::Rename,
            TransactionDetails {
                paths: vec![old.to_string_lossy().into_owned()],
                target_dir: None,
                old_path: Some(old.to_string_lossy().into_owned()),
                new_path: Some(new.to_string_lossy().into_owned()),
                created_links: None,
                moved_links: None,
                directory_attributes: None,
                renamed_dirs: None,
                renamed_item_identity: proof.map(Into::into),
                new_folder_identity: None,
                new_links: Vec::new(),
                pasted_file: None,
                left_links: Vec::new(),
                undo_left: Vec::new(),
                created_files: None,
                created_dirs: None,
                overwritten_files: None,
                moved_files: None,
                moved_file_identities: None,
                moved_directory_identities: None,
                trash_metadata_backups: None,
                moved_dirs: None,
                copied_files: None,
                shared_copies: None,
                copied_file_hashes: None,
                copied_file_identities: None,
                copied_directory_identities: None,
                deleted_items: None,
            },
        ));
        assert!(runtime
            .block_on(crate::commands::ops::undo_last_action(&history))
            .unwrap()
            .is_some());
        assert!(leaf_exists_exactly(&old) && !leaf_exists_exactly(&new));
        assert_eq!(history.summary().redo, Some(TransactionType::Rename));
        assert!(runtime
            .block_on(crate::commands::ops::redo_last_action(&history))
            .unwrap()
            .is_some());
        assert!(leaf_exists_exactly(&new) && !leaf_exists_exactly(&old));
        assert_eq!(history.summary().undo, Some(TransactionType::Rename));
        assert_eq!(
            fs::read(if directory { new.join("child") } else { new }).unwrap(),
            b"selected"
        );
    }
}
