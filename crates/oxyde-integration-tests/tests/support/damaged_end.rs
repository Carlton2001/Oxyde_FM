//! Compressed TARs whose every member can be read, and whose end, which proves them, is cut or
//! changed: their files come out and are told, and nothing is removed because of them.
use super::{native, operation};
use oxyde_archive::commands::archive::{
    extract_archive_file_to, list_archive_contents, prepare_archive_file_for_open,
    with_archive_cache_base_for_tests,
};
use oxyde_archive::utils::archive_mutation_test::with_encoded_hook_for_tests;
use oxyde_core::models::error::{ArchiveUnverified, FilesNotGiven};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use oxyde_platform_api::models::ConflictAction;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

const LAST: &[u8] = b"last";

fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x1234_5678u32;
    let next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    };
    std::iter::repeat_with(next).take(size).collect()
}

fn tar(content: &[u8]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, content) in [("docs/noise.bin", content), ("docs/last.txt", LAST)] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(1_234_567_890);
        header.set_cksum();
        tar.append_data(&mut header, name, content).unwrap();
    }
    tar.into_inner().unwrap()
}

fn compressed(extension: &str, tar: &[u8]) -> Vec<u8> {
    match extension {
        "tar.gz" => {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gz.write_all(tar).unwrap();
            gz.finish().unwrap()
        }
        "tar.xz" => {
            let options = lzma_rust2::XzOptions::with_preset(1);
            let mut xz = lzma_rust2::XzWriter::new(Vec::new(), options).unwrap();
            xz.write_all(tar).unwrap();
            xz.finish().unwrap()
        }
        "tar.bz2" => {
            let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
            bz.write_all(tar).unwrap();
            bz.finish().unwrap()
        }
        "tar.zst" => {
            let mut zst = zstd::stream::Encoder::new(Vec::new(), 1).unwrap();
            zst.include_checksum(true).unwrap();
            zst.write_all(tar).unwrap();
            zst.finish().unwrap()
        }
        _ => {
            let info = lz4_flex::frame::FrameInfo::new().content_checksum(true);
            let mut lz4 = lz4_flex::frame::FrameEncoder::with_frame_info(info, Vec::new());
            lz4.write_all(tar).unwrap();
            lz4.finish().unwrap()
        }
    }
}

/// Each format, cut at its very end and with one byte changed there.
fn damaged(root: &Path, content: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let tar = tar(content);
    let mut archives = Vec::new();
    for extension in ["tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar.lz4"] {
        let whole = compressed(extension, &tar);
        let cut = whole[..whole.len() - 2].to_vec();
        let mut changed = whole;
        let place = changed.len() - 2;
        changed[place] ^= 0x10;
        for (kind, bytes) in [("cut", cut), ("changed", changed)] {
            let archive = root.join(format!("{kind}.{extension}"));
            fs::write(&archive, &bytes).unwrap();
            archives.push((archive, bytes));
        }
    }
    archives
}

/// Said once, with nothing missing.
#[track_caller]
fn told(result: Result<(), String>, archive: &Path) {
    let error = result.expect_err(&archive.display().to_string());
    let left = FilesNotGiven::from_message(&error).unwrap_or_else(|| panic!("{error}"));
    assert!(left.unverified && left.failed == 0, "{error}");
    assert!(left.names.is_empty() && left.archived.is_empty(), "{error}");
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: Result<T, impl ToString>, archive: &(PathBuf, Vec<u8>)) {
    let (path, bytes) = archive;
    let error = result.expect_err(&path.display().to_string()).to_string();
    let unverified = ArchiveUnverified::from_message(&error);
    assert!(unverified, "{}: {error}", path.display());
    assert!(!FilesNotGiven::reported_by(&error), "{error}");
    assert!(fs::read(path).unwrap() == *bytes, "{}", path.display());
}

fn copied(sources: &[PathBuf], target: &Path, is_move: bool) -> Result<(), String> {
    let kind = if is_move {
        FileOpType::Move
    } else {
        FileOpType::Copy
    };
    let target = Some(target.to_path_buf());
    FileOperationManager::perform_copy(&operation(kind), sources.to_vec(), target, is_move, None)
}

pub fn files_come_out_and_are_told_unverified() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let content = noise(200_000);
        for (index, (archive, bytes)) in damaged(temp.path(), &content).into_iter().enumerate() {
            let whole = temp.path().join(format!("whole-{index}"));
            let result = FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive.clone()],
                Some(whole.clone()),
            );
            told(result, &archive);
            let [one, several, folder] = ["one", "several", "folder"].map(|name| {
                let target = temp.path().join(format!("{name}-{index}"));
                fs::create_dir(&target).unwrap();
                target
            });
            let members = ["noise.bin", "last.txt"].map(|name| archive.join("docs").join(name));
            told(copied(&members[..1], &one, false), &archive);
            told(copied(&members, &several, false), &archive);
            told(copied(&[archive.join("docs")], &folder, false), &archive);
            for at in [whole.join("docs"), several, folder.join("docs")] {
                assert!(fs::read(at.join("noise.bin")).unwrap() == content);
                assert_eq!(fs::read(at.join("last.txt")).unwrap(), LAST);
                assert_eq!(fs::read_dir(at).unwrap().count(), 2);
            }
            assert!(fs::read(one.join("noise.bin")).unwrap() == content);
            assert_eq!(fs::read_dir(one).unwrap().count(), 1);
            assert!(fs::read(&archive).unwrap() == bytes);
        }
        // What follows a whole stream is no part of it.
        for extension in ["tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar.lz4"] {
            let archive = temp.path().join(format!("followed.{extension}"));
            let bytes = [compressed(extension, &tar(&content)), noise(700)].concat();
            fs::write(&archive, bytes).unwrap();
            let output = temp.path().join(format!("followed-{extension}"));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive],
                Some(output.clone()),
            )
            .unwrap();
            assert!(fs::read(output.join("docs/noise.bin")).unwrap() == content);
        }
    });
}

pub fn the_archive_is_never_written_again() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let added = temp.path().join("added.txt");
        fs::write(&added, b"added").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (index, archive) in damaged(temp.path(), &noise(200_000))
            .into_iter()
            .enumerate()
        {
            let path = &archive.0;
            // Neither its index nor a copy made before says that its content was proved.
            let listed = list_archive_contents(path.to_string_lossy().into_owned(), "docs".into());
            assert_eq!(listed.unwrap().len(), 2);
            let before = temp.path().join(format!("before-{index}"));
            fs::create_dir(&before).unwrap();
            let member = path.join("docs").join("last.txt");
            told(copied(std::slice::from_ref(&member), &before, false), path);

            let target = temp.path().join(format!("target-{index}"));
            fs::create_dir(&target).unwrap();
            for source in [member.clone(), path.join("docs")] {
                refused(copied(&[source], &target, true), &archive);
                assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
            }
            let deleted = FileOperationManager::perform_delete(
                &operation(FileOpType::Delete),
                vec![member.clone()],
            );
            refused(deleted, &archive);
            for is_move in [false, true] {
                refused(
                    copied(std::slice::from_ref(&added), path, is_move),
                    &archive,
                );
                assert_eq!(fs::read(&added).unwrap(), b"added");
            }
            let renamed = runtime.block_on(oxyde_archive::commands::io::rename_item_controlled(
                member.to_string_lossy().into_owned(),
                path.join("docs/new.txt").to_string_lossy().into_owned(),
                "fast".into(),
                Arc::new(AtomicBool::new(false)),
            ));
            refused(renamed, &archive);
            let folder = oxyde_archive::commands::archive::create_archive_directory_with_quality(
                &path.join("new"),
                "fast",
            );
            refused(folder, &archive);
        }
        let mut names = fs::read_dir(temp.path()).unwrap();
        assert!(names.all(|entry| {
            let name = entry.unwrap().file_name();
            !name.to_string_lossy().starts_with(".oxyde-")
        }));
    });
}

/// An archive that holds links is read again before it replaces its original: one that came out
/// damaged at its very end does not.
pub fn a_rebuilt_archive_that_proves_nothing_replaces_no_other() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        for (name, content) in [("noise.bin", &noise(100_000)[..]), ("gone.txt", b"gone")] {
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, content).unwrap();
        }
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, "link", "noise.bin").unwrap();
        let tar = tar.into_inner().unwrap();
        for extension in ["tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar.lz4"] {
            let archive = temp.path().join(format!("links.{extension}"));
            let bytes = compressed(extension, &tar);
            fs::write(&archive, &bytes).unwrap();
            let delete = || {
                FileOperationManager::perform_delete(
                    &operation(FileOpType::Delete),
                    vec![archive.join("gone.txt")],
                )
            };
            let damaged = std::rc::Rc::new(std::cell::Cell::new(0));
            let count = damaged.clone();
            let damage = move |output: &mut fs::File| {
                count.set(count.get() + 1);
                let mut byte = [0];
                output.seek(SeekFrom::End(-2))?;
                output.read_exact(&mut byte)?;
                output.seek(SeekFrom::End(-2))?;
                output.write_all(&[byte[0] ^ 0x10])
            };
            let refused = with_encoded_hook_for_tests(damage, delete);
            assert_eq!(damaged.get(), 1, "{extension}");
            refused.expect_err(extension);
            assert!(fs::read(&archive).unwrap() == bytes, "{extension}");
            delete().unwrap_or_else(|error| panic!("{extension}: {error}"));
            assert!(fs::read(&archive).unwrap() != bytes, "{extension}");
        }
        // Neither a new archive nor the former one aside.
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 5);
    });
}

pub fn no_file_is_replaced() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let content = noise(200_000);
        for (index, archive) in damaged(temp.path(), &content).into_iter().enumerate() {
            let target = temp.path().join(format!("target-{index}"));
            fs::create_dir_all(target.join("docs")).unwrap();
            let kept = target.join("docs/last.txt");
            fs::write(&kept, b"kept").unwrap();
            let docs = archive.0.join("docs");
            let text = |path: &Path| path.to_string_lossy().into_owned();
            let decided = |last| {
                let decisions = [
                    (text(&docs), ConflictAction::Replace),
                    (text(&docs.join("last.txt")), last),
                ];
                FileOperationManager::perform_copy(
                    &operation(FileOpType::Copy),
                    vec![docs.clone()],
                    Some(target.clone()),
                    false,
                    Some(HashMap::from(decisions)),
                )
            };
            refused(decided(ConflictAction::Replace), &archive);
            assert_eq!(fs::read(&kept).unwrap(), b"kept");
            assert_eq!(fs::read_dir(target.join("docs")).unwrap().count(), 1);
            // Folders merge, and the other files come out.
            told(decided(ConflictAction::Skip), &archive.0);
            assert_eq!(fs::read(&kept).unwrap(), b"kept");
            assert!(fs::read(target.join("docs/noise.bin")).unwrap() == content);
        }
    });
}

pub fn a_member_opens_without_proving_the_archive() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        with_archive_cache_base_for_tests(&base, || {
            for (index, archive) in damaged(temp.path(), &noise(200_000))
                .into_iter()
                .enumerate()
            {
                let member = archive.0.join("docs").join("last.txt");
                // Each opening reads the archive again.
                for _ in 0..2 {
                    let opened = prepare_archive_file_for_open(&member).unwrap();
                    assert_eq!(fs::read(opened).unwrap(), LAST);
                }
                let export = temp.path().join(format!("export-{index}"));
                fs::create_dir(&export).unwrap();
                let exported = extract_archive_file_to(&member, &export).unwrap();
                assert!(exported.unverified);
                assert_eq!(fs::read(exported.path).unwrap(), LAST);
                let target = temp.path().join(format!("target-{index}"));
                fs::create_dir(&target).unwrap();
                refused(copied(&[member], &target, true), &archive);
                assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
            }
        });
    });
}
