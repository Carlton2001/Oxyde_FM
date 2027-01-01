//! What a plain copy and an Undo keep open for each folder is no leak: their guard leaves it out.
use super::*;
use crate::platform::platform;
use crate::systems::{history_directories::Directories, kept_handles};

const FOLDERS: usize = 400;

/// Folders of one file each, the last of which is named here.
fn folders(root: &Path) -> (Vec<PathBuf>, PathBuf) {
    let folders: Vec<_> = (0..FOLDERS)
        .map(|index| root.join(format!("folder-{index:04}")))
        .collect();
    for folder in &folders {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("file.txt"), "content").unwrap();
    }
    let last = folders.last().unwrap().join("file.txt");
    (folders, last)
}

#[test]
fn a_plain_copy_counts_the_folders_it_keeps_open() {
    let temp = tempfile::tempdir().unwrap();
    let (source, target) = (temp.path().join("source"), temp.path().join("target"));
    let (_, last) = folders(&source);
    std::fs::create_dir(&target).unwrap();
    let operation = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Copy,
        vec![source.clone()],
        Some(target.clone()),
        None,
    )));
    let id = operation.lock().unwrap().id.clone();
    let hold = item_outcomes::hold_copy(&id, &last);
    let worker = {
        let (source, target) = (source.clone(), target.clone());
        std::thread::spawn(move || {
            FileOperationManager::perform_copy(&operation, vec![source], Some(target), false, None)
        })
    };
    hold.wait_arrival();
    let open = kept_handles::open();
    hold.release();
    worker.join().unwrap().unwrap();
    assert!(open >= FOLDERS, "{open} handles counted");
    assert!(target.join("source/folder-0399/file.txt").exists());
}

#[test]
fn an_undo_counts_the_folders_it_keeps_open() {
    let temp = tempfile::tempdir().unwrap();
    let (folders, _) = folders(temp.path());
    let directories = Directories::prepare(&[], &folders).unwrap();
    assert!(kept_handles::open() >= FOLDERS);
    assert!(platform().check_broker_pressure().is_ok());
    drop(directories);
}
