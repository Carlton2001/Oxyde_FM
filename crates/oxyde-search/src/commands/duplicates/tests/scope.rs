use super::*;

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"identical").unwrap();
}

/// The folders, relative to `root`, in which the copies found lie.
fn found(root: &Path, searched: &[&str], scope: Scope) -> Vec<String> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let base = std::fs::canonicalize(root).unwrap();
    let base = PathBuf::from(crate::utils::path_text::without_verbatim_prefix(
        base.to_str().unwrap(),
    ));
    let mut folders: Vec<String> = runtime
        .block_on(find_in_scope(
            &DuplicateSearchState::new(),
            searched
                .iter()
                .map(|folder| root.join(folder).to_string_lossy().into_owned())
                .collect(),
            DuplicateSearchOptions {
                by_size: true,
                ..Default::default()
            },
            scope,
        ))
        .unwrap()
        .into_iter()
        .flat_map(|group| group.files)
        .map(|file| {
            Path::new(&file.path)
                .strip_prefix(&base)
                .unwrap()
                .parent()
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    folders.sort();
    folders
}

const ALL: Scope = Scope {
    shown: EVERYTHING,
    managed: None,
};

#[test]
fn names_starting_with_a_dot_follow_what_the_listings_show() {
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("a/same.txt"));
    write(&root.path().join("b/same.txt"));
    write(&root.path().join(".git/same.txt"));
    write(&root.path().join("c/.same.txt"));
    assert_eq!(found(root.path(), &[""], ALL), [".git", "a", "b", "c"]);
    // Windows hides by attribute, Linux by name.
    #[cfg(not(windows))]
    assert_eq!(
        found(
            root.path(),
            &[""],
            Scope {
                shown: Shown::default(),
                managed: None
            }
        ),
        ["a", "b"]
    );
}

#[cfg(windows)]
#[test]
fn hidden_folders_and_files_follow_what_the_listings_show() {
    let root = tempfile::tempdir().unwrap();
    for folder in ["a", "b", "hidden", "c"] {
        write(&root.path().join(folder).join("same.txt"));
    }
    for hidden in ["hidden", r"c\same.txt"] {
        let status = std::process::Command::new("attrib")
            .arg("+h")
            .arg(root.path().join(hidden))
            .status()
            .unwrap();
        assert!(status.success());
    }
    let shown = Scope {
        shown: Shown::default(),
        managed: None,
    };
    assert_eq!(found(root.path(), &[""], ALL), ["a", "b", "c", "hidden"]);
    assert_eq!(found(root.path(), &[""], shown), ["a", "b"]);
    // Given itself, a hidden folder is walked, once, beside the one that passes over it.
    assert_eq!(
        found(root.path(), &["", "hidden"], shown),
        ["a", "b", "hidden"]
    );
}

#[test]
fn managed_folders_are_passed_over_unless_given() {
    let root = tempfile::tempdir().unwrap();
    for folder in ["a", "b", "Applications/one", "Applications/two"] {
        write(&root.path().join(folder).join("same.txt"));
    }
    let scope = Scope {
        shown: EVERYTHING,
        managed: Some(|folder| folder.ends_with("Applications")),
    };
    assert_eq!(found(root.path(), &[""], scope), ["a", "b"]);
    let everywhere = ["Applications/one", "Applications/two", "a", "b"];
    assert_eq!(found(root.path(), &[""], ALL), everywhere);
    for searched in [["", "Applications"], ["Applications", ""]] {
        assert_eq!(found(root.path(), &searched, scope), everywhere);
    }
    assert_eq!(
        found(root.path(), &["", "Applications/one"], scope),
        ["Applications/one", "a", "b"]
    );
}

#[test]
fn trashes_of_every_system_are_never_searched() {
    let root = tempfile::tempdir().unwrap();
    for folder in [
        "a",
        "b",
        ".Trash-1000/files",
        ".Trash/1000/files",
        ".local/share/Trash/files",
        "$RECYCLE.BIN/S-1",
    ] {
        write(&root.path().join(folder).join("same.txt"));
    }
    assert_eq!(found(root.path(), &[""], ALL), ["a", "b"]);
    assert!(found(root.path(), &[".Trash-1000", "a"], ALL).is_empty());
}
