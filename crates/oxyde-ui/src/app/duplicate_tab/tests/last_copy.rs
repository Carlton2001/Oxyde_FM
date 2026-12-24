use super::*;

#[test]
fn a_file_leaves_with_an_operation_on_itself_or_its_folder() {
    let leaving = HashSet::from([
        PathBuf::from("root/deleted"),
        PathBuf::from("root/file.txt"),
    ]);
    assert!(is_leaving("root/file.txt", &leaving));
    assert!(is_leaving("root/deleted/deep/file.txt", &leaving));
    assert!(!is_leaving("root/deleted2/file.txt", &leaving));
    assert!(!is_leaving("root", &leaving));
    assert!(!is_leaving("root/file.txt", &HashSet::new()));
}

fn check(found: &[&Path], leaving: &[&Path]) -> LastCopyCheck {
    let entries = found
        .iter()
        .map(|path| {
            let mut entry = oxyde_platform_api::models::file_entry_from_metadata(
                path,
                &std::fs::symlink_metadata(path).unwrap(),
            );
            entry.duplicate = Some(Default::default());
            FoundFile::of(&entry).unwrap()
        })
        .collect();
    LastCopyCheck {
        found: Arc::new(entries),
        by_size: true,
        leaving: leaving.iter().map(|path| path.to_path_buf()).collect(),
    }
}

/// The names a deletion of `paths` would take the last copy of.
fn refused(check: LastCopyCheck, paths: &[&Path]) -> usize {
    let doomed = paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    check.last_copies(doomed).len()
}

#[test]
fn a_copy_being_deleted_is_none_to_count_on() {
    let folder = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a", "b", "c"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"same").unwrap();
        path
    });
    assert_eq!(refused(check(&[&a, &b, &c], &[]), &[&a]), 0);
    assert_eq!(refused(check(&[&a, &b, &c], &[&b]), &[&a]), 0);
    assert_eq!(refused(check(&[&a, &b, &c], &[&b, &c]), &[&a]), 1);
    assert_eq!(refused(check(&[&a, &b, &c], &[]), &[&a, &b, &c]), 1);
    // Asked again, a deletion under way counts as one.
    assert_eq!(refused(check(&[&a, &b], &[&a]), &[&a]), 0);
}
