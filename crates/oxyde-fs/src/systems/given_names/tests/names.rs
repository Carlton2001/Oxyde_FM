use super::*;

fn names() -> GivenNames {
    GivenNames::new("Copie", FileNameRules::sensitive())
}

fn kept(names: &GivenNames, folder: &Path, name: &str, is_directory: bool) -> String {
    let given = names.give(
        &folder.join(name),
        is_directory,
        Reason::KeptBoth,
        &mut on_disk,
    );
    let given = given.unwrap();
    assert_eq!(given.parent(), Some(folder));
    given.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn an_item_kept_with_another_is_numbered_before_its_extension() {
    let root = tempfile::tempdir().unwrap();
    let names = names();
    for (name, expected) in [
        ("a.txt", "a (2).txt"),
        ("sauvegarde.tar.gz", "sauvegarde (2).tar.gz"),
        ("Sauvegarde.TAR.ZST", "Sauvegarde (2).TAR.ZST"),
        (".tar.gz", ".tar (2).gz"),
        ("LISEZMOI", "LISEZMOI (2)"),
        (".gitignore", ".gitignore (2)"),
        (".config.json", ".config (2).json"),
        ("1. Introduction", "1. Introduction (2)"),
        // A number the name already has may be a date, and is not counted from.
        ("impots (2024).pdf", "impots (2024) (2).pdf"),
    ] {
        assert_eq!(kept(&names, root.path(), name, false), expected);
    }
    assert_eq!(kept(&names, root.path(), "v1.5", true), "v1.5 (2)");
}

#[test]
fn a_name_is_free_on_the_disk_and_among_the_items_of_the_operation() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a (2).txt"), "").unwrap();
    let names = names();
    // Two sources of one name, and a third called as the name the first would take.
    names.plan(&root.path().join("A (3).TXT"));
    assert_eq!(kept(&names, root.path(), "a.txt", false), "a (4).txt");
    assert_eq!(kept(&names, root.path(), "a.txt", false), "a (5).txt");
    let below = root.path().join("dossier");
    assert_eq!(kept(&names, &below, "a.txt", false), "a (2).txt");
}

#[test]
fn a_name_taken_meanwhile_gives_way_to_the_next_one_only_when_it_was_given() {
    let root = tempfile::tempdir().unwrap();
    let names = names();
    let wanted = root.path().join("a.txt");
    let given = names.give(&wanted, false, Reason::KeptBoth, &mut on_disk);
    let given = given.unwrap();
    std::fs::write(&given, "").unwrap();
    let taken = io::Error::from(io::ErrorKind::AlreadyExists);
    let refused = io::Error::from(io::ErrorKind::PermissionDenied);
    assert_eq!(names.another(&given, &refused), None);
    assert_eq!(names.another(&wanted, &taken), None);
    let next = names.another(&given, &taken).unwrap();
    assert_eq!(next, root.path().join("a (3).txt"));
    assert!(names.gave(&next) && !names.gave(&given));

    let beside = names.give(&wanted, false, Reason::BesideSource, &mut on_disk);
    let beside = beside.unwrap();
    assert_eq!(beside, root.path().join("a - Copie.txt"));
    let next = names.another(&beside, &taken).unwrap();
    assert_eq!(next, root.path().join("a - Copie (2).txt"));
}

#[test]
fn a_name_given_on_a_phone_keeps_the_path_of_its_folder() {
    let names = names();
    let wanted = Path::new("mtp://Phone/Interne/DCIM/a.jpg");
    let given = names.give(wanted, false, Reason::KeptBoth, &mut |_| Ok(false));
    let given = given.unwrap();
    assert_eq!(given.to_str(), Some("mtp://Phone/Interne/DCIM/a (2).jpg"));
}

#[test]
fn what_a_renamed_folder_holds_follows_it() {
    let folder = Path::new("cible").join("a");
    let renamed = Path::new("cible").join("a (2)");
    let place = |path: PathBuf| {
        let mut path = path;
        follow(&mut path, &folder, &renamed);
        path.into_os_string()
    };
    assert_eq!(place(folder.clone()), renamed.as_os_str());
    let below = renamed.join("b").join("c.txt");
    assert_eq!(place(folder.join("b").join("c.txt")), below.as_os_str());
    let other = Path::new("cible").join("a b");
    assert_eq!(place(other.clone()), other.as_os_str());
}

#[test]
fn a_name_that_cannot_be_looked_for_again_stays_one_that_was_given() {
    let names = names();
    // No system looks for this one.
    let wanted = std::env::temp_dir().join("a\0b");
    let given = names.give(&wanted, true, Reason::KeptBoth, &mut |_| Ok(false));
    let given = given.unwrap();
    let taken = io::Error::from(io::ErrorKind::AlreadyExists);
    assert_eq!(names.another(&given, &taken), None);
    assert!(names.gave(&given));
}
