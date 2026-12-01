#[cfg(unix)]
use super::target;
use super::{stem_end, strictly_typed, Target};
use oxyde_lib::platform::{FileTypeFilter, FileTypePattern};
use std::path::PathBuf;

#[test]
fn the_stem_ends_before_the_last_extension() {
    assert_eq!(stem_end("report.odt"), 6);
    assert_eq!(stem_end("archive.tar.gz"), 11);
    assert_eq!(stem_end("Untitled"), 8);
    assert_eq!(stem_end(".bashrc"), 7);
    assert_eq!(stem_end(""), 0);
}

#[cfg(unix)]
#[test]
fn targets_tell_folders_files_free_names_and_missing_folders_apart() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, b"a").unwrap();
    let link = folder.path().join("dangling");
    std::os::unix::fs::symlink(folder.path().join("nowhere"), &link).unwrap();
    assert_eq!(target(folder.path()), Target::Folder);
    assert_eq!(target(&file), Target::File);
    assert_eq!(target(&link), Target::File);
    assert_eq!(target(&folder.path().join("b.txt")), Target::Free);
    assert_eq!(
        target(&folder.path().join("missing/b.txt")),
        Target::Unreachable
    );
    assert_eq!(target(&file.join("b.txt")), Target::Unreachable);
}

#[test]
fn a_free_name_without_an_extension_takes_the_one_given() {
    use super::extended;
    use std::path::{Path, PathBuf};
    let folder = Path::new("data");
    assert_eq!(
        extended(&folder.join("report"), Target::Free, Some("txt")),
        Some(PathBuf::from("data").join("report.txt"))
    );
    assert_eq!(
        extended(&folder.join("report.v2"), Target::Free, Some("txt")),
        None
    );
    assert_eq!(extended(&folder.join("report"), Target::Free, None), None);
    // A folder typed to be opened, or a file to be replaced, keeps its name.
    assert_eq!(
        extended(&folder.join("report"), Target::Folder, Some("txt")),
        None
    );
    assert_eq!(
        extended(&folder.join("report"), Target::File, Some("txt")),
        None
    );
}

#[test]
fn strict_types_give_the_shown_filter_s_extension_to_names_it_does_not_show() {
    let text = FileTypeFilter {
        name: "Text".into(),
        patterns: vec![
            FileTypePattern::Glob("*.txt".into()),
            FileTypePattern::Glob("*.md".into()),
        ],
    };
    let typed = |name: &str| strictly_typed(PathBuf::from("/f").join(name), &text);
    assert_eq!(typed("notes.txt"), PathBuf::from("/f/notes.txt"));
    assert_eq!(typed("README.MD"), PathBuf::from("/f/README.MD"));
    assert_eq!(typed("notes"), PathBuf::from("/f/notes.txt"));
    assert_eq!(typed("notes.odt"), PathBuf::from("/f/notes.odt.txt"));
    assert_eq!(typed("notes."), PathBuf::from("/f/notes.txt"));
    let any = FileTypeFilter {
        name: "All".into(),
        patterns: vec![FileTypePattern::Glob("*".into())],
    };
    assert_eq!(
        strictly_typed(PathBuf::from("/f/notes"), &any),
        PathBuf::from("/f/notes")
    );
}

#[test]
fn a_read_only_file_is_refused_and_a_writable_one_kept_unchanged() {
    let folder = tempfile::tempdir().unwrap();
    let (writable, locked) = (folder.path().join("a.txt"), folder.path().join("b.txt"));
    std::fs::write(&writable, b"kept").unwrap();
    std::fs::write(&locked, b"kept").unwrap();
    let mut permissions = std::fs::metadata(&locked).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&locked, permissions).unwrap();
    assert!(!super::read_only(&writable));
    // Root writes whatever the permissions say.
    #[cfg(unix)]
    let root = rustix::process::geteuid().is_root();
    #[cfg(not(unix))]
    let root = false;
    assert_eq!(super::read_only(&locked), !root);
    assert_eq!(std::fs::read(&writable).unwrap(), b"kept");
    let mut permissions = std::fs::metadata(&locked).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&locked, permissions).unwrap();
}
