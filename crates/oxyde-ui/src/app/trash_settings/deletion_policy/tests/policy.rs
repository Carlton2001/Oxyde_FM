use super::DeletePolicy;
use oxyde_fs::commands::ops::TrashSystemConfig;

#[test]
fn policy_distinguishes_drives_and_accepts_windows_path_forms() {
    let mut policy = DeletePolicy::default();
    assert!(policy.replace(
        0,
        (
            vec![("C:\\".into(), true), ("D:\\".into(), false)],
            Vec::new()
        )
    ));
    for path in [
        r"C:\folder\file.txt",
        "c:/folder/file.txt",
        r"\\?\C:\folder\file.txt",
    ] {
        assert!(policy.for_path(path), "{path}");
    }
    assert!(!policy.for_path(r"D:\folder\file.txt"));
}

// A share has no Recycle Bin: labels and icons announce a permanent deletion.
#[test]
fn shares_and_drives_without_recycle_bin_delete_permanently() {
    let mut policy = DeletePolicy::default();
    policy.replace(
        0,
        (
            vec![("C:\\".into(), false), ("Z:\\".into(), true)],
            vec!["Z:\\".into()],
        ),
    );
    for path in [
        r"\\server\share\file.txt",
        r"\\?\UNC\server\share\file.txt",
        r"Z:\file.txt",
    ] {
        assert!(policy.for_path(path), "{path}");
    }
    assert!(!policy.for_path(r"C:\file.txt"));
    // Saving Recycle Bin settings never gives one to a drive without it.
    policy.saved(&[TrashSystemConfig {
        drive_path: "Z:\\".into(),
        max_size_mb: 0,
        nuke_on_delete: false,
        forced_by_policy: false,
    }]);
    assert!(policy.for_path(r"Z:\file.txt"));
}

#[test]
fn saved_settings_win_over_a_stale_background_snapshot() {
    let mut policy = DeletePolicy::default();
    let revision = policy.revision();
    policy.saved(&[TrashSystemConfig {
        drive_path: "C:\\".into(),
        max_size_mb: 100,
        nuke_on_delete: true,
        forced_by_policy: false,
    }]);
    assert!(!policy.replace(revision, (vec![("C:\\".into(), false)], Vec::new())));
    assert!(policy.for_path("C:/file.txt"));
    assert!(policy.replace(
        policy.revision(),
        (vec![("C:\\".into(), false)], Vec::new())
    ));
    assert!(!policy.for_path("C:/file.txt"));
}

#[test]
fn longest_mount_root_controls_the_label() {
    let mut policy = DeletePolicy::default();
    policy.replace(
        0,
        (
            vec![("C:\\".into(), true), ("C:\\mounted\\".into(), false)],
            Vec::new(),
        ),
    );
    assert!(!policy.for_path("C:/mounted/file.txt"));
    assert!(policy.for_path("C:/mounted-other/file.txt"));
}

#[test]
fn the_kept_answer_follows_the_selection_and_the_drives() {
    let drives = |c, d| (vec![("C:\\".into(), c), ("D:\\".into(), d)], Vec::new());
    let mut policy = DeletePolicy::default();
    policy.replace(0, drives(true, false));
    let mut tab = crate::workspace::TabState::new("test".into(), r"C:\folder".into());
    tab.selected_paths = [r"C:\folder\a.txt".to_owned()].into();
    assert!(policy.for_selection(&tab));
    assert!(policy.for_selection(&tab));
    tab.selected_paths.insert(r"D:\b.txt".into());
    assert!(!policy.for_selection(&tab));
    policy.replace(0, drives(true, true));
    assert!(policy.for_selection(&tab));
}
