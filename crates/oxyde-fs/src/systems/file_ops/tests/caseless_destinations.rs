use super::*;
use std::path::Path;

/// Names differing only by case reach one file on vfat, exFAT or a casefold folder:
/// `OXYDE_TEST_CASELESS=<mount>[:<mount>…]`.
#[test]
fn names_differing_by_case_are_told_apart_where_the_destination_ignores_case() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_CASELESS") else {
        return;
    };
    for mount in std::env::split_paths(&mounts) {
        let sources = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir_in(&mount).unwrap();
        let upper = sources.path().join("Report.txt");
        std::fs::create_dir(sources.path().join("b")).unwrap();
        let lower = sources.path().join("b/report.txt");
        std::fs::write(&upper, b"upper").unwrap();
        std::fs::write(&lower, b"lower").unwrap();
        let op = operation();
        FileOperationManager::perform_copy(
            &op,
            vec![upper.clone(), lower.clone()],
            Some(target.path().to_path_buf()),
            false,
            None,
        )
        .unwrap();
        for (name, content) in [("Report.txt", "upper"), ("report (2).txt", "lower")] {
            let arrived = std::fs::read_to_string(target.path().join(name)).unwrap();
            assert_eq!(arrived, content, "{}", mount.display());
        }
    }
}

/// A name only Linux takes is replaced without a question, and Undo and
/// Redo follow the one given: `OXYDE_TEST_WINDOWS_NAMES=<mount>[:<mount>…]`.
#[test]
fn names_the_destination_refuses_are_replaced() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_WINDOWS_NAMES") else {
        return;
    };
    let tree = |root: &Path| {
        let mut found = std::collections::BTreeMap::new();
        for entry in walkdir::WalkDir::new(root).into_iter().map(Result::unwrap) {
            if entry.file_type().is_file() {
                let path = entry.path().strip_prefix(root).unwrap();
                let text = std::fs::read_to_string(entry.path()).unwrap();
                found.insert(path.to_string_lossy().into_owned(), text);
            }
        }
        found
    };
    for mount in std::env::split_paths(&mounts) {
        for kind in [FileOpType::Copy, FileOpType::Move] {
            let sources = tempfile::tempdir().unwrap();
            let target = tempfile::tempdir_in(&mount).unwrap();
            let names = ["10:30.txt", "10?30.txt", "etc.", "d:/x*y", "d:/sub /z|"];
            std::fs::create_dir_all(sources.path().join("d:/sub ")).unwrap();
            // Two folders at the root and two below: none takes what the other holds.
            for name in ["d?/x*y", "d?/a|/in", "d?/a*/in"] {
                let path = sources.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, name).unwrap();
            }
            for name in names {
                std::fs::write(sources.path().join(name), name).unwrap();
            }
            let before = tree(sources.path());
            let selected = ["10:30.txt", "10?30.txt", "etc.", "d:", "d?"];
            let op = Arc::new(Mutex::new(FileOperation::new(
                kind.clone(),
                selected.map(|name| sources.path().join(name)).to_vec(),
                Some(target.path().to_path_buf()),
                None,
            )));
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let history = Arc::new(HistoryManager::new());
            runtime.block_on(FileOperationManager::execute_operation(
                history.clone(),
                op.clone(),
            ));
            assert_eq!(op.lock().unwrap().status, OpStatus::Completed);
            let expected = [
                ("10_30.txt", "10:30.txt"),
                ("10_30 (2).txt", "10?30.txt"),
                ("etc_", "etc."),
                ("d_/x_y", "d:/x*y"),
                ("d_/sub/z_", "d:/sub /z|"),
            ];
            let expected = expected.map(|(name, text)| (name.to_string(), text.to_string()));
            let mut expected: std::collections::BTreeMap<_, _> = expected.into();
            expected.insert("d_ (2)/x_y".into(), "d?/x*y".into());
            let mut arrived = tree(target.path());
            // Listed in any order.
            let inside = ["d_ (2)/a_/in", "d_ (2)/a_ (2)/in"].map(|name| arrived[name].clone());
            assert_ne!(inside[0], inside[1]);
            for (name, text) in ["d_ (2)/a_/in", "d_ (2)/a_ (2)/in"].iter().zip(inside) {
                assert!(text.starts_with("d?/a"));
                expected.insert(name.to_string(), text);
            }
            assert_eq!(arrived, expected);
            arrived.clear();
            runtime
                .block_on(crate::commands::ops::undo_last_action(&history))
                .unwrap();
            assert_eq!(tree(target.path()), Default::default());
            assert_eq!(tree(sources.path()), before);
            runtime
                .block_on(crate::commands::ops::redo_last_action(&history))
                .unwrap();
            assert_eq!(tree(target.path()), expected);
        }
    }
}
