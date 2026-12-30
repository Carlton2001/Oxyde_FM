use super::*;

fn entry(path: &str) -> ConflictEntry {
    let file = |path: &str| oxyde_platform_api::models::FileEntry {
        path: path.into(),
        ..Default::default()
    };
    ConflictEntry {
        name: path.into(),
        source: file(path),
        target: file(path),
    }
}

#[test]
fn one_dialog_asks_about_every_folder_and_each_keeps_its_items() {
    let folder = |name: &str, paths: &[&str]| {
        let paths = paths.iter().map(|path| path.to_string()).collect();
        (name.to_string(), paths)
    };
    let folders = Folders::from([
        folder("free", &["1"]),
        folder("one", &["2", "3"]),
        folder("two", &["4"]),
        folder("unread", &["5"]),
    ]);
    let checked = sorted(folders.clone(), |paths, folder| match folder.as_str() {
        "free" => Ok(Vec::new()),
        "unread" => Err(CommandError::PathError("unread".into())),
        _ => Ok(vec![entry(&paths[0])]),
    });
    assert_eq!(checked.free, Folders::from([folder("free", &["1"])]));
    assert!(checked.failure.is_some());
    let taken = checked.taken.unwrap();
    let asked: Vec<_> = taken.conflicts.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(asked, ["2", "4"]);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let pending = PendingFileOperation::moves_back(taken, runtime.handle().clone(), None);
    assert!(pending.is_move);
    assert_eq!(pending.paths, ["2", "3", "4"]);
    // The user skips the second.
    let mut paths = pending.paths;
    paths.retain(|path| path != "2");
    assert_eq!(
        pending.target.sorted(paths),
        Folders::from([folder("one", &["3"]), folder("two", &["4"])])
    );
}
