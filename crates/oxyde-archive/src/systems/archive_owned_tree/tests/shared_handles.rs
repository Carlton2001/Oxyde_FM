//! What the files of a folder keep of it, through one handle they share.
use super::*;
use crate::platform::windows_reparse_tests::{junction, Retarget};
use std::fs;

#[test]
fn files_and_folders_share_the_handle_of_their_parent() {
    let temp = tempfile::tempdir().unwrap();
    let mut tree = OwnedTree::temporary(temp.path()).unwrap();
    let root = tree.path().to_path_buf();
    drop(tree.create_file(&root.join("docs/one")).unwrap());
    drop(tree.create_file(&root.join("docs/two")).unwrap());
    drop(tree.create_file(&root.join("three")).unwrap());
    let docs = &tree.directories[&root.join("docs")];
    for name in ["docs/one", "docs/two"] {
        assert!(Arc::ptr_eq(
            &tree.files[&root.join(name)].parent,
            &docs.tracking
        ));
    }
    for entry in [docs, &tree.files[&root.join("three")]] {
        assert!(Arc::ptr_eq(&entry.parent, &tree.root.tracking));
    }
    // The folder's own entry can go first: its files still reach it.
    tree.directories.remove(&root.join("docs"));
    drop(tree);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert_eq!(fs::read_dir(root.join("docs")).unwrap().count(), 0);
}

#[test]
fn folders_stay_in_place_while_decoding_and_a_replacement_is_left_alone() {
    let temp = tempfile::tempdir().unwrap();
    let mut tree = OwnedTree::temporary(temp.path()).unwrap();
    let root = tree.path().to_path_buf();
    let (docs, empty) = (root.join("docs"), root.join("empty"));
    drop(tree.create_file(&docs.join("owned")).unwrap());
    tree.ensure_directory(&empty).unwrap();
    let away = temp.path().join("away");
    for folder in [&docs, &empty] {
        assert!(fs::rename(folder, &away).is_err());
        assert!(fs::remove_dir(folder).is_err());
    }
    tree.release();
    // The handle of a file keeps its folder in place, that of an empty folder does not.
    assert!(fs::rename(&docs, &away).is_err());
    fs::rename(&empty, &away).unwrap();
    fs::create_dir(&empty).unwrap();
    drop(tree);
    assert!(empty.is_dir() && away.is_dir());
    assert!(!docs.exists());
}

#[test]
fn a_folder_turned_into_a_junction_while_decoding_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("witness"), b"unchanged").unwrap();
    let template = temp.path().join("template");
    junction(&template, &outside);
    let mut tree = OwnedTree::temporary(temp.path()).unwrap();
    let root = tree.path().to_path_buf();
    drop(tree.create_file(&root.join("first")).unwrap());
    tree.ensure_directory(&root.join("docs")).unwrap();
    let retarget = Retarget::new(&root.join("docs"), &template);
    retarget.apply();
    assert!(tree.create_file(&root.join("docs/second")).is_err());
    assert!(tree.create_file(&root.join("docs/sub/third")).is_err());
    assert!(tree.check_at(&root.join("docs")).is_err());
    drop((retarget, tree));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
    assert_eq!(fs::read(outside.join("witness")).unwrap(), b"unchanged");
    assert!(!root.join("first").exists());
    fs::remove_dir(template).unwrap();
}
