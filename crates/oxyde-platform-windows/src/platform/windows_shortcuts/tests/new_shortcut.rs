use super::*;
use std::path::Path;

/// What Explorer reads in the shortcut made for `target`.
fn made(target: &Path) -> crate::models::ShortcutInfo {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("made.lnk");
    std::fs::write(&path, &*new_shortcut(target).unwrap()).unwrap();
    get_shortcut_info(&path).unwrap()
}

/// The folder without the `\\?\` form, as the interface writes paths.
fn plain(folder: &Path) -> std::path::PathBuf {
    let long = std::fs::canonicalize(folder).unwrap();
    long.to_str().unwrap().trim_start_matches(r"\\?\").into()
}

#[test]
fn a_file_starts_in_its_folder_and_a_folder_in_none() {
    let root = tempfile::tempdir().unwrap();
    let root = plain(root.path());
    let file = root.join("100% & %TEMP% (é) 中.txt");
    std::fs::write(&file, b"x").unwrap();

    let shortcut = made(&file);
    assert_eq!(Path::new(&shortcut.target), file);
    assert_eq!(Path::new(&shortcut.working_dir), root);

    let shortcut = made(&root);
    assert_eq!(Path::new(&shortcut.target), root);
    assert_eq!(shortcut.working_dir, "");
}

#[test]
fn a_drive_root_and_a_long_path_keep_their_whole_target() {
    let drive = std::env::var("SystemDrive").unwrap() + "\\";
    assert_eq!(made(Path::new(&drive)).target, drive);

    let root = tempfile::tempdir().unwrap();
    let mut folder = plain(root.path());
    for _ in 0..4 {
        folder.push("a".repeat(80));
    }
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("deep.txt");
    std::fs::write(&file, b"x").unwrap();
    assert!(file.as_os_str().len() > 320);

    // The Shell writes short names where a whole path would not fit.
    let target = std::fs::canonicalize(made(&file).target).unwrap();
    assert_eq!(target, std::fs::canonicalize(&file).unwrap());
}

#[test]
fn a_shortcut_gets_a_copy_of_itself() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.lnk");
    std::fs::write(&first, &*new_shortcut(root.path()).unwrap()).unwrap();
    assert_eq!(
        &*new_shortcut(&first).unwrap(),
        std::fs::read(&first).unwrap()
    );
}
