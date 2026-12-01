use super::{create, list, usable, DocumentTemplate};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn labels(entries: &[DocumentTemplate]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            DocumentTemplate::File { label, .. } => label.clone(),
            DocumentTemplate::Folder { label, .. } => format!("{label}/"),
        })
        .collect()
}

fn names(names: &[&str]) -> impl Iterator<Item = String> {
    names
        .iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>()
        .into_iter()
}

#[test]
fn home_root_and_relative_folders_are_not_templates() {
    let home = Path::new("/home/user");
    assert_eq!(usable(None, Some(home)), None);
    assert_eq!(usable(Some(PathBuf::from("/home/user")), Some(home)), None);
    assert_eq!(usable(Some(PathBuf::from("/home/user/")), Some(home)), None);
    assert_eq!(usable(Some(PathBuf::from("/")), Some(home)), None);
    assert_eq!(usable(Some(PathBuf::from("Templates")), Some(home)), None);
    assert_eq!(
        usable(Some(PathBuf::from("/home/user/Modèles")), Some(home)),
        Some(PathBuf::from("/home/user/Modèles"))
    );
}

#[test]
fn files_keep_their_names_in_natural_order_and_folders_become_submenus() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["Note 10.txt", "note 9.txt", "Lettre.odt"] {
        fs::write(dir.path().join(name), "x").unwrap();
    }
    fs::create_dir_all(dir.path().join("Bureau/Vide")).unwrap();
    fs::write(dir.path().join("Bureau/Facture.ods"), "x").unwrap();
    let entries = list(dir.path(), false);
    assert_eq!(
        labels(&entries),
        ["Bureau/", "Lettre.odt", "note 9.txt", "Note 10.txt"]
    );
    // An empty subfolder is left out.
    let DocumentTemplate::Folder { entries, .. } = &entries[0] else {
        panic!("folder expected")
    };
    assert_eq!(labels(entries), ["Facture.ods"]);
}

#[test]
fn hidden_files_follow_the_hidden_setting_and_hidden_folders_never_show() {
    let dir = tempfile::tempdir().unwrap();
    for name in [".gitignore", "draft~", "listed.txt", "shown.txt"] {
        fs::write(dir.path().join(name), "x").unwrap();
    }
    fs::write(dir.path().join(".hidden"), "listed.txt\n").unwrap();
    fs::create_dir(dir.path().join(".git")).unwrap();
    fs::write(dir.path().join(".git/HEAD"), "x").unwrap();
    assert_eq!(labels(&list(dir.path(), false)), ["shown.txt"]);
    assert_eq!(
        labels(&list(dir.path(), true)),
        [".gitignore", ".hidden", "draft~", "listed.txt", "shown.txt"]
    );
}

#[test]
fn levels_and_entries_are_bounded_as_in_nautilus() {
    let dir = tempfile::tempdir().unwrap();
    let mut folder = dir.path().to_path_buf();
    for level in 1..=6 {
        folder.push(format!("level {level}"));
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(format!("file {level}.txt")), "x").unwrap();
    }
    let mut depth = 0;
    let mut entries = list(dir.path(), false);
    while let Some(children) = entries.into_iter().find_map(|entry| match entry {
        DocumentTemplate::Folder { entries, .. } => Some(entries),
        DocumentTemplate::File { .. } => None,
    }) {
        depth += 1;
        entries = children;
    }
    assert_eq!(depth, 5);

    let many = tempfile::tempdir().unwrap();
    for index in 0..40 {
        fs::write(many.path().join(format!("{index:02}.txt")), "x").unwrap();
    }
    let entries = list(many.path(), false);
    assert_eq!(entries.len(), 30);
    assert_eq!(labels(&entries).last().map(String::as_str), Some("29.txt"));
}

#[test]
fn links_are_followed_and_special_files_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("source.txt"), "x").unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("source.txt"),
        dir.path().join("link.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("broken.txt")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        dir.path().join("pipe"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o644),
        0,
    )
    .unwrap();
    assert_eq!(labels(&list(dir.path(), false)), ["link.txt"]);
}

#[test]
fn a_copy_takes_the_first_free_name_and_the_default_permissions() {
    let templates = tempfile::tempdir().unwrap();
    let template = templates.path().join("Script.sh");
    fs::write(&template, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&template, fs::Permissions::from_mode(0o700)).unwrap();
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("Script.sh"), "taken").unwrap();

    let created = create(
        folder.path(),
        &template,
        &mut names(&["Script.sh", "Script (1).sh"]),
    )
    .unwrap();
    assert_eq!(created, folder.path().join("Script (1).sh"));
    assert_eq!(fs::read_to_string(&created).unwrap(), "#!/bin/sh\n");
    assert_eq!(
        fs::read_to_string(folder.path().join("Script.sh")).unwrap(),
        "taken"
    );
    let mode = fs::metadata(&created).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode & 0o111,
        0,
        "the template's execute bits are not copied"
    );
    assert_eq!(mode & 0o600, 0o600);

    let error = create(folder.path(), &template, &mut names(&["Script.sh"])).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
}

#[test]
fn invalid_names_and_sources_create_nothing() {
    let templates = tempfile::tempdir().unwrap();
    let template = templates.path().join("Note.txt");
    fs::write(&template, "x").unwrap();
    let folder = tempfile::tempdir().unwrap();
    for name in ["", ".", "..", "a/b"] {
        let error = create(folder.path(), &template, &mut names(&[name])).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
    assert!(create(Path::new("relative"), &template, &mut names(&["Note.txt"])).is_err());
    assert!(create(folder.path(), templates.path(), &mut names(&["Note.txt"])).is_err());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}
