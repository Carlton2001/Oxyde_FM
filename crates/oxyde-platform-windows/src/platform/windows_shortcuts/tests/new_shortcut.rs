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
fn a_drive_root_and_a_long_path_lead_to_their_whole_target() {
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

    let item = std::fs::canonicalize(item_of(&new_shortcut(&file).unwrap())).unwrap();
    assert_eq!(item, std::fs::canonicalize(&file).unwrap());
    let shortcut = made(&file);
    // The Shell writes short names where a whole path would not fit. A volume without them has
    // it cut, and no folder to start in.
    if let Ok(target) = std::fs::canonicalize(shortcut.target) {
        assert_eq!(target, std::fs::canonicalize(&file).unwrap());
        let started = std::fs::canonicalize(shortcut.working_dir).unwrap();
        assert_eq!(started, std::fs::canonicalize(&folder).unwrap());
    } else {
        assert_eq!(shortcut.working_dir, "");
    }
}

/// Where the item in the shortcut leads, which Explorer opens before its written path.
fn item_of(shortcut: &[u8]) -> std::path::PathBuf {
    use windows::core::Interface;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoTaskMemFree, IPersistStream, CLSCTX_INPROC_SERVER,
    };
    use windows::Win32::UI::Shell::{
        ILFree, IShellLinkW, SHCreateMemStream, SHGetNameFromIDList, ShellLink, SIGDN_FILESYSPATH,
    };
    let _com = super::super::windows_com::ComApartment::sta_or_existing().unwrap();
    // SAFETY: COM calls on objects created here, whose buffers are freed once read.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let stream = SHCreateMemStream(Some(shortcut)).unwrap();
        link.cast::<IPersistStream>()
            .unwrap()
            .Load(&stream)
            .unwrap();
        let item = link.GetIDList().unwrap();
        let name = SHGetNameFromIDList(item, SIGDN_FILESYSPATH).unwrap();
        let path = name.to_string().unwrap();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        ILFree(Some(item));
        path.trim_start_matches(r"\\?\").into()
    }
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
