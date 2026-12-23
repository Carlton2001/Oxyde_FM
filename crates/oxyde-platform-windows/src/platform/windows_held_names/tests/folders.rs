use super::*;
use crate::platform::platform;
use crate::platform::windows_reparse_tests::junction;
use std::path::PathBuf;

/// The folders of `path`, from the root down, held as `HeldParents` does.
fn held(path: &Path) -> Vec<Arc<KeptFile>> {
    let ancestors: Vec<_> = path.ancestors().collect();
    ancestors
        .into_iter()
        .rev()
        .map(|folder| Arc::new(platform().hold_operation_directory(folder).unwrap().into()))
        .collect()
}

fn fixed(requested: &Path) -> bool {
    let resolved = platform().canonical_path(requested).unwrap();
    let directory = platform()
        .hold_resolved_operation_directory(&resolved)
        .unwrap();
    let folders = [held(requested), held(&resolved)].concat();
    are_fixed(&folders, &directory, &resolved)
}

fn folder(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn a_plain_local_folder_is_fixed_whatever_its_spelling() {
    let root = tempfile::tempdir().unwrap();
    let inner = folder(root.path(), "Parent/École_日本語");
    assert!(fixed(&inner));
    assert!(fixed(&root.path().join("PARENT").join("École_日本語")));
    assert!(fixed(&std::fs::canonicalize(&inner).unwrap()));
    assert!(fixed(inner.ancestors().last().unwrap()));
}

#[test]
fn a_link_anywhere_in_the_path_leaves_the_names_unproven() {
    let root = tempfile::tempdir().unwrap();
    let target = folder(root.path(), "target");
    folder(&target, "inner");
    // At the same depth as its target, so that only the names tell them apart.
    let link = root.path().join("link");
    junction(&link, &target);
    assert!(!fixed(&link));
    assert!(!fixed(&link.join("inner")));
    assert!(fixed(&target.join("inner")));
    std::fs::remove_dir(link).unwrap();
}

#[test]
fn a_missing_or_foreign_handle_leaves_the_names_unproven() {
    let root = tempfile::tempdir().unwrap();
    let selected = std::fs::canonicalize(folder(root.path(), "a/selected")).unwrap();
    let other = std::fs::canonicalize(folder(root.path(), "b/selected")).unwrap();
    let open = |path: &Path| platform().hold_resolved_operation_directory(path).unwrap();
    let both = |path: &Path| [held(path), held(path)].concat();
    let folders = both(&selected);
    assert!(are_fixed(&folders, &open(&selected), &selected));
    assert!(!are_fixed(&folders, &open(&other), &selected));
    assert!(!are_fixed(&folders, &open(&selected), &other));
    assert!(!are_fixed(&folders[1..], &open(&selected), &selected));
    assert!(!are_fixed(&held(&selected), &open(&selected), &selected));
    assert!(!are_fixed(&[], &open(&selected), &selected));
    let mut mixed = both(&selected);
    let parent = mixed.len() - 2;
    mixed[parent] = held(&other)[parent - held(&other).len()].clone();
    assert!(!are_fixed(&mixed, &open(&selected), &selected));
}
