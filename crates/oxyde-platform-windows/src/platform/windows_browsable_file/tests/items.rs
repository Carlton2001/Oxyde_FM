use super::*;

/// Files without content: the Shell tells a folder by its type.
fn browsable(name: &str) -> bool {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join(name);
    std::fs::write(&file, b"").unwrap();
    let _com = ComApartment::sta().unwrap();
    with_browsable(&file.to_string_lossy(), |_| ()).is_some()
}

#[test]
fn ordinary_files_are_left_to_explorer() {
    for name in ["notes.txt", "picture.png", "program.exe", "no extension"] {
        assert!(!browsable(name), "{name}");
    }
}

#[test]
fn a_cabinet_is_also_a_folder() {
    assert!(browsable("files.cab"));
}

#[test]
fn explorer_is_told_from_other_programs() {
    assert!(is_explorer(r"C:\WINDOWS\Explorer.exe"));
    assert!(!is_explorer(r"C:\Program Files\7-Zip\7zFM.exe"));
    assert!(!is_explorer(r"C:\Tools\explorer.exe\other.exe"));
}

#[test]
fn folders_and_missing_files_are_left_to_explorer() {
    let folder = tempfile::tempdir().unwrap();
    assert!(open(&folder.path().to_string_lossy()).is_none());
    assert!(open(&folder.path().join("missing.zip").to_string_lossy()).is_none());
}
