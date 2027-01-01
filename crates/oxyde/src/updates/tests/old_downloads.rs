use super::*;

const SETUP: &str = "Oxyde_FM_2.3.3_x64-setup.exe";

#[test]
fn only_an_old_folder_holding_a_release_alone_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let hold = |folder: &str, files: &[&str]| {
        std::fs::create_dir(root.path().join(folder)).unwrap();
        for file in files {
            std::fs::write(root.path().join(folder).join(file), b"x").unwrap();
        }
    };
    hold("oxyde-update-setup", &[SETUP]);
    hold("oxyde-update-linux", &["oxyde-2.3.3-x86_64-linux.tar.gz"]);
    let left = [
        ("other-update-setup", vec![SETUP]),
        ("oxyde-update-empty", vec![]),
        ("oxyde-update-more", vec![SETUP, "notes.txt"]),
        ("oxyde-update-named", vec!["Oxyde_FM_mine_x64-setup.exe"]),
        ("oxyde-update-photo", vec!["photo.jpg"]),
    ];
    for (folder, files) in &left {
        hold(folder, files);
    }
    std::fs::create_dir_all(root.path().join("oxyde-update-nested").join(SETUP)).unwrap();
    std::fs::write(root.path().join("oxyde-update-file"), b"x").unwrap();

    let now = SystemTime::now();
    let names = || {
        let mut names: Vec<_> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let all = names();
    // Fresh, or from a clock that was ahead.
    remove_old_downloads(root.path(), now + KEPT_FOR / 2);
    remove_old_downloads(root.path(), now - KEPT_FOR);
    assert_eq!(names(), all);

    remove_old_downloads(root.path(), now + KEPT_FOR * 2);
    let mut kept: Vec<_> = left.iter().map(|(folder, _)| *folder).collect();
    kept.extend(["oxyde-update-nested", "oxyde-update-file"]);
    kept.sort();
    assert_eq!(names(), kept);
    for (folder, files) in &left {
        for file in files {
            assert!(root.path().join(folder).join(file).exists());
        }
    }
}
