use super::{shell_path, shell_selection};
use crate::platform::windows_com::ComApartment;

#[test]
fn shell_array_preserves_files_from_different_directories() {
    let _com = ComApartment::sta().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let paths: Vec<_> = [
        first.path().join("first.txt"),
        second.path().join("second.txt"),
    ]
    .into_iter()
    .map(|path| {
        std::fs::write(&path, b"selection").unwrap();
        path.to_string_lossy().into_owned()
    })
    .collect();
    let selection = shell_selection(&paths).unwrap();
    assert_eq!(unsafe { selection.GetCount().unwrap() }, 2);
}

#[test]
fn system_properties_data_contains_every_selected_shell_identity() {
    verify_properties_identities(false);
}

#[test]
fn sibling_properties_keep_their_real_parent_and_relative_children() {
    verify_properties_identities(true);
}

fn verify_properties_identities(same_parent: bool) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::ReleaseStgMedium;
    use windows::Win32::UI::Shell::CFSTR_SHELLIDLIST;
    use windows::Win32::UI::Shell::{ILCombine, SHGetPathFromIDListW};
    let _com = ComApartment::sta().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let second_parent = if same_parent {
        first.path()
    } else {
        second.path()
    };
    let paths: Vec<_> = [
        first.path().join("first.zip"),
        second_parent.join("second.zip"),
    ]
    .into_iter()
    .map(|path| {
        std::fs::write(&path, b"properties").unwrap();
        path.to_string_lossy().into_owned()
    })
    .collect();
    let data = super::properties_data_object(&paths).unwrap();
    unsafe {
        let format = RegisterClipboardFormatW(PCWSTR(CFSTR_SHELLIDLIST.as_ptr()));
        assert_ne!(format, 0);
        let descriptor = FORMATETC {
            cfFormat: format as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        data.QueryGetData(&descriptor).ok().unwrap();
        let mut medium = data.GetData(&descriptor).unwrap();
        let memory = medium.u.hGlobal;
        let length = GlobalSize(memory);
        let pointer = GlobalLock(memory);
        let count = if !pointer.is_null() && length >= 16 {
            Some(pointer.cast::<u32>().read_unaligned())
        } else {
            None
        };
        let mut identities = Vec::new();
        let mut parent_path = None;
        if count == Some(2) {
            let offsets = pointer.cast::<u32>();
            let parent_offset = offsets.add(1).read_unaligned() as usize;
            assert!(parent_offset < length);
            let parent = pointer.cast::<u8>().add(parent_offset).cast();
            let mut wide = [0u16; 260];
            if SHGetPathFromIDListW(parent, &mut wide).as_bool() {
                parent_path = Some(String::from_utf16_lossy(
                    &wide[..wide.iter().position(|c| *c == 0).unwrap()],
                ));
            }
            for index in 0..2 {
                let offset = offsets.add(index + 2).read_unaligned() as usize;
                assert!(offset < length);
                let child = pointer.cast::<u8>().add(offset).cast();
                let full = ILCombine(Some(parent), Some(child));
                let _full = super::super::windows_com::TaskMemory::new(full);
                let mut wide = [0u16; 260];
                if !full.is_null() && SHGetPathFromIDListW(full, &mut wide).as_bool() {
                    identities.push(String::from_utf16_lossy(
                        &wide[..wide.iter().position(|c| *c == 0).unwrap()],
                    ));
                }
            }
        }
        if !pointer.is_null() {
            let _ = GlobalUnlock(memory);
        }
        ReleaseStgMedium(&mut medium);
        assert_eq!(count, Some(2), "The properties API must receive both PIDLs");
        let normalize = |path: &str| path.replace('/', "\\").to_lowercase();
        assert_eq!(
            identities.iter().map(|p| normalize(p)).collect::<Vec<_>>(),
            paths.iter().map(|p| normalize(p)).collect::<Vec<_>>()
        );
        if same_parent {
            assert_eq!(
                parent_path.as_deref().map(normalize),
                Some(normalize(first.path().to_str().unwrap()))
            );
        }
    }
}

// `notes.` and `notes` are two files; the Shell would only ever reach `notes`.
#[test]
fn names_the_shell_would_trim_are_refused() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("notes"), b"twin").unwrap();
    for name in ["notes.", "notes ", r"dir.\file.txt"] {
        let path = root.path().join(name).to_string_lossy().into_owned();
        assert!(shell_path(&path).is_err(), "{name}");
        assert!(shell_selection(&[path]).is_err(), "{name}");
    }
    let plain = root.path().join("notes").to_string_lossy().into_owned();
    assert_eq!(shell_path(&plain).unwrap(), root.path().join("notes"));
}

/// The identifiers of each path, looked up from the desktop down.
fn one_by_one(paths: &[String]) -> Vec<super::IdList> {
    paths
        .iter()
        .map(|path| super::parse(&super::shell_wide(path).unwrap()).unwrap())
        .collect()
}

fn assert_same(paths: &[String]) {
    use windows::Win32::UI::Shell::{ILGetSize, ILIsEqual};
    let found = super::identifiers(paths).unwrap();
    assert_eq!(found.len(), paths.len());
    for ((found, expected), path) in found.iter().zip(one_by_one(paths)).zip(paths) {
        let (found, expected) = (found.pointer(), expected.pointer());
        unsafe {
            assert!(ILIsEqual(found, expected).as_bool(), "{path}");
            assert_eq!(ILGetSize(Some(found)), ILGetSize(Some(expected)), "{path}");
        }
    }
}

#[test]
fn items_looked_up_in_their_folder_keep_their_identifiers() {
    use std::os::windows::ffi::OsStringExt;
    let _com = ComApartment::sta().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let other = folder.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::create_dir(folder.path().join("sub.zip")).unwrap();
    let surrogate = std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x62]);
    let mut paths = Vec::new();
    for name in ["é 🦀.txt", "b.lnk", "c, d;e&f.tar.gz", "%TEMP%", "sub.zip"] {
        let path = folder.path().join(name);
        if !path.exists() {
            std::fs::write(&path, b"x").unwrap();
        }
        paths.push(path);
    }
    for path in [
        folder.path().join(&surrogate),
        other.join("a"),
        other.join("b"),
    ] {
        std::fs::write(&path, b"x").unwrap();
        paths.push(path);
    }
    // Back in the first folder, and the folder itself.
    paths.push(folder.path().join("%TEMP%"));
    paths.push(folder.path().to_path_buf());
    let text = |path: &std::path::PathBuf| crate::utils::path_text::encode(path);
    assert_same(&paths.iter().map(text).collect::<Vec<_>>());

    // Known folders and drives, which the Shell also shows elsewhere. Only read.
    let windows = std::env::var("SystemRoot").unwrap();
    let mut known = vec![
        r"C:\Windows".to_owned(),
        r"C:\Users".to_owned(),
        format!(r"{windows}\System32"),
        format!(r"{windows}\Fonts"),
        r"C:\Users\Public\Desktop".to_owned(),
        r"C:\Users\Public\Documents".to_owned(),
    ];
    if let Ok(home) = std::env::var("USERPROFILE") {
        known.extend(["Desktop", "Documents", "Downloads"].map(|name| format!(r"{home}\{name}")));
    }
    known.retain(|path| std::path::Path::new(path).exists());
    assert_same(&known);
    for folder in &known {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let files = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
        // The Shell's own folders, such as Fonts, refuse some of their files either way.
        let (files, refused): (Vec<_>, Vec<_>) = files
            .take(4)
            .map(|entry| text(&entry.path()))
            .partition(|path| super::parse(&super::shell_wide(path).unwrap()).is_ok());
        eprintln!("{folder}: {} files, refused {refused:?}", files.len());
        assert_same(&files);
        for path in refused {
            assert!(super::identifiers(&[path.clone(), path]).is_err());
        }
    }
    assert!(super::identifiers(&[text(&paths[0]), text(&folder.path().join("gone"))]).is_err());
}
