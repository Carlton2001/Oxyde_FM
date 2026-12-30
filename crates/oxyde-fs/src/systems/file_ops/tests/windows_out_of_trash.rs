//! What is cut from the Recycle Bin and pasted.
use super::*;
use std::path::Path;

/// The rights of `path` as `icacls` words them, without its name.
fn rights(path: &Path) -> String {
    let told = icacls(path, &[]);
    let told = told.replace(&*path.to_string_lossy(), "");
    let lines = told
        .lines()
        .map(str::trim)
        .filter(|line| line.contains(":("));
    lines.collect::<Vec<_>>().join("\n")
}

fn icacls(path: &Path, arguments: &[&str]) -> String {
    let mut command = std::process::Command::new("icacls");
    let done = command.arg(path).args(arguments).output().unwrap();
    assert!(done.status.success(), "{done:?}");
    String::from_utf8_lossy(&done.stdout).into_owned()
}

/// Where the bin put `item`.
fn recycled(item: &Path) -> PathBuf {
    let listed = crate::commands::ops::list_trash().unwrap();
    let mut listed = listed.into_iter();
    let found = listed.find(|entry| Path::new(&entry.original_path) == item);
    found.unwrap().path.into()
}

#[::core::prelude::v1::test]
fn what_is_cut_from_the_bin_takes_the_rights_of_its_new_folder() {
    let _turn = the_trash();
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target");
    std::fs::create_dir(&target).unwrap();
    icacls(&target, &["/grant", "*S-1-5-7:(OI)(CI)R"]);
    std::fs::write(target.join("new.txt"), b"new").unwrap();
    std::fs::create_dir(target.join("new")).unwrap();
    let (file, folder) = (root.path().join("file.txt"), root.path().join("folder"));
    std::fs::write(&file, b"file").unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("inside.txt"), b"inside").unwrap();
    // Beside them, not from the bin: a move keeps its rights.
    let other = root.path().join("other.txt");
    std::fs::write(&other, b"other").unwrap();
    let kept = rights(&other);
    let items = [file.clone(), folder.clone()];
    crate::platform::platform()
        .shell_delete(&items, true)
        .unwrap();
    let mut sources: Vec<_> = items.iter().map(|item| recycled(item)).collect();
    assert_ne!(rights(&sources[0]), rights(&target.join("new.txt")));
    sources.push(other);

    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        sources,
        Some(target.clone()),
        None,
    )));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let history = Arc::new(HistoryManager::new());
    runtime.block_on(FileOperationManager::execute_operation(history, op.clone()));
    assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
    let given = rights(&target.join("new.txt"));
    assert_eq!(rights(&target.join("file.txt")), given);
    assert_eq!(rights(&target.join("folder/inside.txt")), given);
    assert_eq!(rights(&target.join("folder")), rights(&target.join("new")));
    assert_eq!(rights(&target.join("other.txt")), kept);
    assert_ne!(kept, given);
}
