//! The handles archive operations keep for each file and folder: how many archives of tiny
//! files need, and what happens once the ceiling they share is reached.
use super::{native, operation, test_slots::alone};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind, ArchiveRecoveryFailure};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use oxyde_platform_api::systems::kept_handles::{self, HandleRoom};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

/// A ZIP of these entries: folders end with a slash, a file holds its own name.
fn zip_of(path: &Path, entries: impl IntoIterator<Item = String>) {
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(fs::File::create(path).unwrap()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for name in entries {
        if name.ends_with('/') {
            zip.add_directory(name, options).unwrap();
        } else {
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
    }
    zip.finish().unwrap();
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = walkdir::WalkDir::new(folder)
        .min_depth(1)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.path().strip_prefix(folder).unwrap();
            name.to_string_lossy().replace('\\', "/")
        })
        .collect();
    names.sort();
    names
}

fn members(archive: &Path) -> Vec<String> {
    let archive = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
    let mut names: Vec<_> = archive
        .file_names()
        .map(|name| name.unwrap().trim_end_matches('/').to_owned())
        .collect();
    names.sort();
    names
}

fn extract(archive: &Path, target: &Path) -> Result<(), String> {
    FileOperationManager::perform_extract(
        &operation(FileOpType::Extract),
        vec![archive.into()],
        Some(target.into()),
    )
}

fn transfer(source: PathBuf, target: &Path, is_move: bool) -> Result<(), String> {
    let kind = if is_move {
        FileOpType::Move
    } else {
        FileOpType::Copy
    };
    FileOperationManager::perform_copy(
        &operation(kind),
        vec![source],
        Some(target.into()),
        is_move,
        None,
    )
}

/// Two handles for each file and three for each folder exceeded those allowed to the whole
/// process beyond some 3,900 files.
#[test]
fn an_archive_of_thousands_of_files_is_extracted() {
    let _slot = alone();
    extract_all((0..5000).map(|n| format!("{n}.txt")).collect());
}

/// Its handles alone exceed what the process may hold otherwise.
#[test]
fn an_archive_of_thousands_of_folders_is_extracted() {
    let _slot = alone();
    extract_all((0..4200).map(|n| format!("{}/{n}/", n % 7)).collect());
}

fn extract_all(entries: Vec<String>) {
    native(|| {
        oxyde_platform_api::platform::platform().raise_open_file_limit();
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("many.zip");
        zip_of(&archive, entries.iter().cloned());
        let target = temp.path().join("target");
        extract(&archive, &target).unwrap();
        for entry in &entries {
            let path = target.join(entry);
            if entry.ends_with('/') {
                assert!(path.is_dir(), "{entry}");
            } else {
                assert_eq!(fs::read(path).unwrap(), entry.as_bytes());
            }
        }
        assert_eq!(kept_handles::open(), 0);
    });
}

/// The rebuild finds each source, its copy and its place in the view still open.
#[test]
fn thousands_of_files_move_into_an_archive() {
    let _slot = alone();
    native(|| {
        oxyde_platform_api::platform::platform().raise_open_file_limit();
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("target.zip");
        zip_of(&archive, ["there".to_owned()]);
        let many = temp.path().join("many");
        fs::create_dir(&many).unwrap();
        for n in 0..1700 {
            fs::write(many.join(format!("{n}.txt")), b"tiny").unwrap();
        }
        transfer(many.clone(), &archive, true).unwrap();
        assert!(!many.exists());
        assert_eq!(members(&archive).len(), 1702);
        assert_eq!(kept_handles::open(), 0);
    });
}

/// Cancelled among many files, an extraction closes and removes all it created and only
/// that; until then nobody can put another folder in place of one of its own.
#[test]
fn a_cancelled_extraction_gives_its_handles_back_and_keeps_foreign_files() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("many.zip");
        zip_of(&archive, (0..900).map(|n| format!("{}/{n}", n % 30)));
        let target = temp.path().join("target");
        let op = operation(FileOpType::Extract);
        let cancel = op.lock().unwrap().cancel_flag.clone();
        let (folder, mut files) = (target.join("7"), 0);
        let result = with_hook_for_tests(
            move |stage, _, _| {
                if stage != Stage::OutputComplete {
                    return Ok(());
                }
                files += 1;
                if files == 600 {
                    // Six hundred files, thirty folders held twice.
                    assert_eq!(kept_handles::open(), 600 + 2 * 30);
                    if cfg!(windows) {
                        assert!(fs::rename(&folder, folder.with_file_name("away")).is_err());
                    }
                    fs::write(folder.join("foreign"), b"keep").unwrap();
                    cancel.store(true, Ordering::Relaxed);
                }
                Ok(())
            },
            || {
                FileOperationManager::perform_extract(
                    &op,
                    vec![archive.clone()],
                    Some(target.clone()),
                )
            },
        );
        assert!(result.is_err());
        assert_eq!(names(&target), ["7", "7/foreign"]);
        assert_eq!(fs::read(target.join("7/foreign")).unwrap(), b"keep");
        assert_eq!(kept_handles::open(), 0);
        // None stays claimed either.
        drop(leaving(0));
    });
}

/// Leaves `room` handles to the operations of this process.
fn leaving(room: usize) -> HandleRoom {
    let taken = HandleRoom::counted();
    taken
        .set_aside(kept_handles::limit() - kept_handles::open() - room)
        .unwrap();
    taken
}

/// Runs `operation` with too few handles, then with the `needed` ones: until then it is
/// refused with the limit and `unchanged` holds.
fn only_with(needed: usize, operation: impl Fn() -> Result<(), String>, unchanged: impl Fn()) {
    for room in [needed / 2, needed - 1] {
        let taken = leaving(room);
        let error = operation().expect_err(&format!("room for {room} is enough"));
        drop(taken);
        let failure = ArchiveLimitFailure::from_message(&error)
            .unwrap_or_else(|| panic!("room for {room}: {error}"));
        assert_eq!(failure.kind, ArchiveLimitKind::OpenFiles);
        assert_eq!(failure.limit, kept_handles::limit() as u64);
        assert!(
            ArchiveRecoveryFailure::from_message(&error).is_none(),
            "room for {room} left files behind: {error}"
        );
        assert_eq!(kept_handles::open(), 0);
        unchanged();
    }
    let _taken = leaving(needed);
    operation().unwrap();
}

const TREE: [&str; 4] = ["a/", "a/b/", "a/b/one", "a/two"];

fn tree() -> impl Iterator<Item = String> {
    TREE.into_iter().map(str::to_owned)
}

#[test]
fn an_extraction_beyond_the_ceiling_leaves_nothing() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("tree.zip");
        zip_of(&archive, tree());
        let target = temp.path().join("target");
        // One handle for a file, two for a folder.
        only_with(
            2 + 2 * 2,
            || extract(&archive, &target),
            || assert_eq!(names(temp.path()), ["tree.zip"]),
        );
        assert_eq!(names(&target), ["a", "a/b", "a/b/one", "a/two"]);
    });
}

// On Linux the view keeps no descriptor once decoded: the numbers differ.
#[cfg(windows)]
#[test]
fn a_transfer_beyond_the_ceiling_changes_neither_side() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("tree.zip");
        zip_of(&archive, tree().chain(["rest".to_owned()]));
        let before = fs::read(&archive).unwrap();
        let out = temp.path().join("out");
        fs::create_dir(&out).unwrap();
        let unchanged = || {
            assert_eq!(names(temp.path()), ["out", "tree.zip"]);
            assert!(fs::read(&archive).unwrap() == before);
        };
        // The view's own six, then those of the folders read and of their copies: three less
        // than decoding took for its folders.
        only_with(9, || transfer(archive.join("a"), &out, false), unchanged);
        assert_eq!(names(&out), ["a", "a/b", "a/b/one", "a/two"]);
        fs::remove_dir_all(out.join("a")).unwrap();
        // The sources, their copies and the rebuild are set aside too.
        only_with(18, || transfer(archive.join("a"), &out, true), unchanged);
        assert_eq!(names(&out), ["a", "a/b", "a/b/one", "a/two"]);
        assert_eq!(members(&archive), ["rest"]);
    });
}

#[cfg(windows)]
#[test]
fn a_change_to_an_archive_beyond_the_ceiling_keeps_the_original() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("tree.zip");
        zip_of(&archive, tree());
        let added = temp.path().join("added");
        fs::create_dir_all(added.join("c")).unwrap();
        fs::write(added.join("c/three"), b"three").unwrap();
        let before = fs::read(&archive).unwrap();
        let unchanged = || {
            assert_eq!(
                names(temp.path()),
                ["added", "added/c", "added/c/three", "tree.zip"]
            );
            assert!(fs::read(&archive).unwrap() == before);
        };
        only_with(20, || transfer(added.clone(), &archive, true), unchanged);
        assert!(!added.exists());
        assert!(members(&archive).contains(&"added/c/three".to_owned()));

        let before = fs::read(&archive).unwrap();
        only_with(
            14,
            || {
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("new"),
                    "fast",
                )
                .map_err(|error| error.to_string())
            },
            || {
                assert_eq!(names(temp.path()), ["tree.zip"]);
                assert!(fs::read(&archive).unwrap() == before);
            },
        );
        assert!(members(&archive).contains(&"new".to_owned()));
    });
}
