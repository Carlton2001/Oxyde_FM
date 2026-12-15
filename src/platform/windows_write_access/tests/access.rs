use super::*;

fn icacls(path: &Path, arguments: &[&str]) {
    let status = std::process::Command::new("icacls")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap()
        .status;
    assert!(status.success(), "icacls {arguments:?}");
}

#[test]
fn only_subfolders_that_refuse_adding_files_and_folders_are_listed() {
    let root = tempfile::tempdir().unwrap();
    let (open, folders_only, locked) = (
        root.path().join("open"),
        root.path().join("folders-only"),
        root.path().join("locked"),
    );
    for folder in [&open, &folders_only, &locked] {
        std::fs::create_dir(folder).unwrap();
    }
    // A deny entry for Everyone binds administrators too, elevated or not.
    icacls(&folders_only, &["/deny", "*S-1-1-0:(WD)"]);
    icacls(&locked, &["/deny", "*S-1-1-0:(WD,AD)"]);
    let paths = [&open, &folders_only, &locked, &root.path().join("missing")]
        .map(|path| path.to_string_lossy().into_owned());
    let denied = denied_subfolders(root.path(), paths.to_vec());
    for folder in [&folders_only, &locked] {
        icacls(folder, &["/remove:d", "*S-1-1-0"]);
    }
    assert_eq!(denied, [paths[2].clone()]);
    assert!(!denies_writes(root.path()));
    assert!(!denies_writes(Path::new(
        "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"
    )));
}

#[test]
fn only_links_to_another_computer_are_left_unasked() {
    let root = tempfile::tempdir().unwrap();
    let local = root.path().join("local");
    std::fs::create_dir(&local).unwrap();
    let junction = root.path().join("junction");
    crate::platform::windows_reparse_tests::junction(&junction, &local);
    assert!(!links_to_share(&local));
    assert!(!links_to_share(&junction));
    // Symbolic links need Developer Mode or the privilege; a junction cannot reach a share.
    let share = root.path().join("share");
    if std::os::windows::fs::symlink_dir(r"\\127.0.0.1\oxyde-missing-share", &share).is_ok() {
        assert!(links_to_share(&share));
    }
}

#[test]
fn a_server_share_that_does_not_answer_takes_no_paste() {
    let share = r"\\127.0.0.1\oxyde-missing-share".to_string();
    assert_eq!(
        denied_subfolders(Path::new(r"\\127.0.0.1"), vec![share.clone()]),
        vec![share]
    );
}
