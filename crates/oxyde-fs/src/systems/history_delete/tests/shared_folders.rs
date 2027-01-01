//! The items of a deletion share the guards of their folders, and free them in time.
use super::*;
use crate::systems::kept_handles;
use std::fs;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

fn files(folder: &Path, count: usize) -> Vec<PathBuf> {
    fs::create_dir_all(folder).unwrap();
    let paths = (0..count).map(|index| folder.join(format!("{index}.txt")));
    paths
        .inspect(|path| fs::write(path, "content").unwrap())
        .collect()
}

fn prepared(paths: &[PathBuf]) -> Vec<PreparedDelete> {
    let mut folders = Folders::default();
    paths
        .iter()
        .map(|path| PreparedDelete::new_in(path, &mut folders).unwrap())
        .collect()
}

fn handles() -> usize {
    let mut count = 0;
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
    count as usize
}

#[test]
fn a_file_keeps_one_handle_besides_those_of_its_folder() {
    let root = tempfile::tempdir().unwrap();
    let paths = files(root.path(), 1_000);
    let before = handles();
    let selected = prepared(&paths);
    // Tests running beside open a few of their own.
    let kept = handles().saturating_sub(before);
    assert!(kept < 1_500, "{kept} handles");
    assert!(kept_handles::open() >= 1_000);
    assert!(platform().check_broker_pressure().is_ok());
    drop(selected);
}

#[test]
fn a_selected_folder_goes_although_files_inside_it_were_selected_too() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    let mut paths = files(&folder, 3);
    paths.extend(files(&folder.join("below"), 2));
    paths.push(folder.clone());
    let selected = collapse_roots(prepared(&paths));
    assert_eq!(selected.len(), 1);
    fs::rename(&folder, root.path().join("recycled")).unwrap();
}

#[test]
fn a_folder_stays_in_place_while_one_of_its_files_waits() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    let mut selected = prepared(&files(&folder, 2));
    selected.pop();
    assert!(fs::rename(&folder, root.path().join("moved")).is_err());
    drop(selected);
    fs::rename(&folder, root.path().join("moved")).unwrap();
}
