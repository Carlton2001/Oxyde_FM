//! Items of one name in a transfer all arrive, through the native archive worker too.
#![cfg(target_os = "windows")]
#[path = "../../platform-native/built_binary.rs"]
mod built_binary;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use oxyde_platform_api::models::ConflictAction;
use oxyde_platform_api::utils::archive_io_protocol::with_worker_executable_for_tests;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

fn zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

/// Transfers `sources`, each to replace what has its name in `target`.
fn transfer(sources: Vec<PathBuf>, target: PathBuf, is_move: bool) {
    let resolutions = sources
        .iter()
        .map(|path| (path.to_string_lossy().into_owned(), ConflictAction::Replace))
        .collect();
    let op = Arc::new(Mutex::new(FileOperation::new(
        if is_move {
            FileOpType::Move
        } else {
            FileOpType::Copy
        },
        sources.clone(),
        Some(target.clone()),
        None,
    )));
    FileOperationManager::perform_copy(&op, sources, Some(target), is_move, Some(resolutions))
        .unwrap();
}

/// The files of `archive`, by name.
fn unzip(archive: &Path) -> Vec<(String, String)> {
    let mut archive = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
    let mut files: Vec<_> = (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut content = String::new();
            file.read_to_string(&mut content).unwrap();
            (file.name().unwrap().to_string(), content)
        })
        .collect();
    files.sort();
    files
}

fn files(items: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut items: Vec<_> = items
        .iter()
        .map(|(name, content)| (name.to_string(), content.to_string()))
        .collect();
    items.sort();
    items
}

#[test]
fn files_of_one_name_all_arrive_in_a_folder() {
    for is_move in [false, true] {
        let root = tempfile::tempdir().unwrap();
        for name in ["a", "b", "target"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        let a = root.path().join("a/report.txt");
        let b = root.path().join("b/report.txt");
        let target = root.path().join("target");
        fs::write(&a, b"source A").unwrap();
        fs::write(&b, b"source B").unwrap();
        fs::write(target.join("report.txt"), b"original").unwrap();
        transfer(vec![a.clone(), b.clone()], target.clone(), is_move);
        assert_eq!((a.exists(), b.exists()), (!is_move, !is_move));
        assert_eq!(fs::read(target.join("report.txt")).unwrap(), b"source A");
        assert_eq!(
            fs::read(target.join("report (2).txt")).unwrap(),
            b"source B"
        );
        assert_eq!(fs::read_dir(target).unwrap().count(), 2);
    }
}

#[test]
fn files_of_one_name_all_arrive_in_an_archive() {
    with_worker_executable_for_tests(&built_binary::path("oxyde-archive-io-worker"), || {
        for is_move in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let archive = root.path().join("target.zip");
            zip(&archive, &[("report.txt", b"original")]);
            let sources: Vec<_> = ["a", "b"]
                .into_iter()
                .map(|parent| {
                    let dir = root.path().join(parent);
                    fs::create_dir(&dir).unwrap();
                    let source = dir.join("report.txt");
                    fs::write(&source, parent.as_bytes()).unwrap();
                    source
                })
                .collect();
            transfer(sources.clone(), archive.clone(), is_move);
            let expected = files(&[("report.txt", "a"), ("report (2).txt", "b")]);
            assert_eq!(unzip(&archive), expected);
            assert!(sources.iter().all(|source| source.exists() != is_move));
        }
    });
}

#[test]
fn files_of_one_name_all_arrive_from_an_archive() {
    with_worker_executable_for_tests(&built_binary::path("oxyde-archive-io-worker"), || {
        for is_move in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let archive = root.path().join("sources.zip");
            zip(
                &archive,
                &[("a/report.txt", b"first"), ("b/report.txt", b"second")],
            );
            let target = root.path().join("target");
            fs::create_dir(&target).unwrap();
            fs::write(target.join("report.txt"), b"original").unwrap();
            let sources = vec![archive.join("a/report.txt"), archive.join("b/report.txt")];
            transfer(sources, target.clone(), is_move);
            let left = unzip(&archive);
            let left = left.iter().filter(|(name, _)| !name.ends_with('/')).count();
            assert_eq!(left, if is_move { 0 } else { 2 });
            assert_eq!(fs::read(target.join("report.txt")).unwrap(), b"first");
            assert_eq!(fs::read(target.join("report (2).txt")).unwrap(), b"second");
            assert_eq!(fs::read_dir(target).unwrap().count(), 2);
        }
    });
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    oxyde_platform_windows::platform::install();
    oxyde_archive::systems::archive_operations::install();
}
