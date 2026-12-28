use super::*;

fn names(name: &str, is_directory: bool, apart: Apart) -> Vec<String> {
    let names = FreeNames::new(name.as_ref(), is_directory, apart).unwrap();
    let text = |name: OsString| name.into_string().unwrap();
    names.take(3).map(text).collect()
}

#[test]
fn a_copy_is_told_apart_before_its_extension() {
    let copy = Apart::Copy("Copie");
    assert_eq!(
        names("École.txt", false, copy),
        [
            "École - Copie.txt",
            "École - Copie (2).txt",
            "École - Copie (3).txt"
        ]
    );
    assert_eq!(names("dossier.ext", true, copy)[0], "dossier.ext - Copie");
    assert_eq!(names("a.tar.gz", false, copy)[0], "a - Copie.tar.gz");
    assert_eq!(names(".profile", false, copy)[0], ".profile - Copie");
    assert!(FreeNames::new("a".as_ref(), false, Apart::Copy("a/b")).is_err());
}

#[test]
fn an_item_kept_with_another_is_numbered_from_two() {
    assert_eq!(
        names("a.txt", false, Apart::Number),
        ["a (2).txt", "a (3).txt", "a (4).txt"]
    );
}

#[test]
fn a_long_name_loses_the_end_of_its_stem() {
    let root = tempfile::tempdir().unwrap();
    let stem = "a".repeat(250);
    for apart in [Apart::Copy("Copie"), Apart::Number] {
        for name in names(&format!("{stem}.txt"), false, apart) {
            assert_eq!(name.len(), 255, "{name}");
            assert!(name.starts_with("aaaa") && name.ends_with(").txt") || name.ends_with("e.txt"));
            std::fs::write(root.path().join(name), b"x").unwrap();
        }
    }
}

#[test]
fn a_long_name_is_cut_between_characters() {
    // Two units on Windows, four bytes elsewhere.
    let stem = "😀".repeat(if cfg!(windows) { 125 } else { 62 });
    for name in names(&format!("a{stem}.txt"), false, Apart::Number) {
        assert!(name_length(name.as_ref()) <= 255);
        assert!(!name.contains('\u{fffd}'));
    }
}

#[test]
fn an_extension_as_long_as_a_name_is_cut_with_it() {
    let name = format!("a.{}", "b".repeat(252));
    let given = names(&name, false, Apart::Number);
    assert!(given[0].starts_with("a.bbb") && given[0].ends_with("b (2)"));
    assert_eq!(given[0].len(), 255);
}

#[cfg(unix)]
#[test]
fn a_name_that_is_no_text_keeps_its_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let name = OsStr::from_bytes(b"caf\xe9.txt");
    let mut names = FreeNames::new(name, false, Apart::Number).unwrap();
    assert_eq!(names.next().unwrap().as_bytes(), b"caf\xe9 (2).txt");
    let mut long = vec![0xe9; 250];
    long.extend(b".txt");
    let mut names = FreeNames::new(OsStr::from_bytes(&long), false, Apart::Number).unwrap();
    let given = names.next().unwrap();
    assert_eq!(given.len(), 255);
    assert!(given.as_bytes().ends_with(b"\xe9 (2).txt"));
}
