//! What an archive operation asks when one of its items fails, and what becomes of the others.

// `assert!(cfg!(windows))` tells what only Windows may do.
#![allow(clippy::assertions_on_constants)]

use super::{native, operation};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_core::models::error::{FilesNotGiven, MemberLeft, MEMBER_DAMAGED};
use oxyde_fs::systems::file_ops::{
    FailedItem, FailedStep, FailureAnswer, FileOpType, FileOperation, FileOperationManager,
};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

/// A file or a folder that nobody else reads, until it is dropped.
struct Closed {
    #[cfg(windows)]
    _file: fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Closed {
    #[cfg(windows)]
    fn new(path: &Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        let _file = options.open(path).unwrap();
        Self { _file }
    }
    #[cfg(unix)]
    fn new(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        let path = path.to_path_buf();
        Self { path }
    }
}

#[cfg(unix)]
impl Drop for Closed {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o755));
    }
}

/// `work` on an operation whose questions `answer` settles, and those asked.
fn asked<T>(
    kind: FileOpType,
    sources: &[PathBuf],
    turbo: bool,
    answer: impl FnMut(&FailedItem) -> FailureAnswer + Send + 'static,
    work: impl FnOnce(&Arc<Mutex<FileOperation>>) -> T,
) -> (T, Vec<FailedItem>) {
    let mut op = FileOperation::new(kind, sources.to_vec(), None, None).asking_about_failures();
    op.set_turbo(turbo);
    answering(op, answer, work)
}

pub(crate) fn answering<T>(
    op: FileOperation,
    mut answer: impl FnMut(&FailedItem) -> FailureAnswer + Send + 'static,
    work: impl FnOnce(&Arc<Mutex<FileOperation>>) -> T,
) -> (T, Vec<FailedItem>) {
    let op = Arc::new(Mutex::new(op));
    let (done, waiting) = (Arc::new(AtomicBool::new(false)), op.clone());
    let ended = done.clone();
    let user = std::thread::spawn(move || {
        let mut asked = Vec::new();
        while !ended.load(Ordering::Acquire) {
            let item = waiting.lock().unwrap().failed_item();
            if let Some(item) = item {
                let answer = answer(&item);
                assert!(waiting
                    .lock()
                    .unwrap()
                    .answer_failure(item.question, answer));
                asked.push(item);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        asked
    });
    let result = work(&op);
    done.store(true, Ordering::Release);
    (result, user.join().unwrap())
}

fn noise(seed: u8, length: usize) -> Vec<u8> {
    let mut state = 0x9E37_79B9u32 ^ u32::from(seed);
    let next = |_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    };
    (0..length).map(next).collect()
}

/// Every file below `folder`, `/` between names.
fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(at) = folders.pop() {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap().to_string_lossy();
                found.insert(name.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// What the archive gives to an extraction that fails for nothing.
fn content(archive: &Path) -> BTreeMap<String, Vec<u8>> {
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("all");
    let op = FileOperation::new(FileOpType::Extract, Vec::new(), None, None);
    let op = Arc::new(Mutex::new(op));
    let sources = vec![archive.to_path_buf()];
    FileOperationManager::perform_extract(&op, sources, Some(target.clone())).unwrap();
    files(&target)
}

fn left(result: Result<(), String>) -> FilesNotGiven {
    let error = result.unwrap_err();
    FilesNotGiven::from_message(&error).expect(&error)
}

const NEW: [&str; 4] = ["new.zip", "new.7z", "new.tar", "new.tar.gz"];

fn compress(
    sources: &[PathBuf],
    archive: &Path,
    answer: impl FnMut(&FailedItem) -> FailureAnswer + Send + 'static,
) -> (Result<(), String>, Vec<FailedItem>) {
    asked(FileOpType::Compress, sources, false, answer, |op| {
        FileOperationManager::perform_compress(op, sources.to_vec(), Some(archive.to_path_buf()))
    })
}

pub fn a_new_archive_goes_without_what_the_user_skips() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let docs = temp.path().join("docs");
        fs::create_dir_all(docs.join("shut")).unwrap();
        for name in ["a.txt", "m.txt", "shut/in.txt", "z.txt"] {
            fs::write(docs.join(name), name).unwrap();
        }
        let sources = [docs.clone()];
        for name in NEW {
            let archive = temp.path().join(name);
            let closed = (
                Closed::new(&docs.join("m.txt")),
                Closed::new(&docs.join("shut")),
            );
            let (result, asked) = compress(&sources, &archive, |_| FailureAnswer::Skip);
            let mut names: Vec<_> = asked.iter().map(|item| item.source.clone()).collect();
            names.sort();
            assert_eq!(names, [docs.join("m.txt"), docs.join("shut")], "{name}");
            for item in &asked {
                assert_eq!(item.step, FailedStep::Compression);
                assert!(item.others && item.retry && !item.administrator, "{item:?}");
                assert_eq!(item.destination.parent(), Some(&*archive.join("docs")));
            }
            let mut told = left(result);
            told.names.sort();
            assert_eq!(
                (told.failed, told.total, told.skipped),
                (2, 5, true),
                "{name}"
            );
            assert_eq!(told.names.len(), 2);
            for (told, expected) in told.names.iter().zip(["docs/m.txt", "docs/shut"]) {
                assert_eq!(told.replace('\\', "/"), expected);
            }
            let kept: Vec<_> = content(&archive).into_keys().collect();
            assert_eq!(kept, ["docs/a.txt", "docs/z.txt"], "{name}");
            fs::remove_file(&archive).unwrap();
            // Said once for all.
            let (result, asked) = compress(&sources, &archive, |_| FailureAnswer::SkipAll);
            assert_eq!((left(result).failed, asked.len()), (2, 1), "{name}");
            assert_eq!(content(&archive).len(), 2);
            fs::remove_file(&archive).unwrap();
            // Tried again once they can be read.
            let mut closed = Some(closed);
            let (result, asked) = compress(&sources, &archive, move |_| {
                drop(closed.take());
                FailureAnswer::Retry
            });
            assert_eq!((result, asked.len()), (Ok(()), 1), "{name}");
            assert_eq!(content(&archive).len(), 4);
            fs::remove_file(&archive).unwrap();
        }
    });
}

/// On Windows the next small sources are opened before their turn (`sources_ahead`): what
/// happens to them meanwhile shows at their turn all the same.
pub fn a_source_changed_before_its_turn_is_read_as_it_is_then() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let docs = temp.path().join("docs");
        let target = temp.path().join("new.zip");
        let fill = || {
            fs::create_dir(&docs).unwrap();
            for index in 0..40 {
                fs::write(docs.join(format!("{index:02}.txt")), "before").unwrap();
            }
        };
        // Once the first one is read, the time for the others to be opened.
        let meanwhile = |work: Box<dyn Fn()>| {
            let first = Cell::new(true);
            move |stage: Stage, _: &Path, _: &Path| {
                if stage == Stage::BrokerBeforeSourceRead && first.replace(false) {
                    std::thread::sleep(Duration::from_millis(500));
                    work();
                }
                Ok(())
            }
        };
        // The order of a folder is its disk's.
        let sources = [temp.path().join("first.txt"), docs.clone()];
        fs::write(&sources[0], "first").unwrap();
        fill();
        let folder = docs.clone();
        let change = Box::new(move || {
            let path = |name: &str| folder.join(name);
            fs::write(path("05.txt"), "after!").unwrap();
            fs::write(path("06.txt"), "longer than before").unwrap();
            fs::rename(path("07.txt"), path("../aside.txt")).unwrap();
            fs::write(path("07.txt"), "before").unwrap();
            fs::remove_file(path("08.txt")).unwrap();
        });
        let (result, asked) = with_hook_for_tests(meanwhile(change), || {
            compress(&sources, &target, |_| FailureAnswer::Skip)
        });
        let mut names: Vec<_> = asked.iter().map(|item| item.source.clone()).collect();
        names.sort();
        assert_eq!(
            names,
            ["06.txt", "07.txt", "08.txt"].map(|name| docs.join(name))
        );
        assert_eq!(left(result).failed, 3);
        let kept = content(&target);
        assert_eq!(kept.len(), 38);
        assert_eq!(kept["docs/05.txt"], b"after!");
        fs::remove_file(&target).unwrap();
        // None is still open once the operation has returned.
        fs::remove_dir_all(&docs).unwrap();

        fill();
        let op = operation(FileOpType::Compress);
        op.lock().unwrap().sources = sources.to_vec();
        let flag = op.lock().unwrap().cancel_flag.clone();
        let cancel = Box::new(move || flag.store(true, Ordering::Release));
        let result = with_hook_for_tests(meanwhile(cancel), || {
            FileOperationManager::perform_compress(&op, sources.to_vec(), Some(target.clone()))
        });
        assert!(result.is_err() && !target.exists());
        fs::remove_dir_all(&docs).unwrap();
    });
}

/// Names of a file and of a folder that no archive holds as they are.
fn names_no_archive_holds() -> [std::ffi::OsString; 2] {
    #[cfg(windows)]
    return [[0x61, 0xd800], [0x62, 0xd800]]
        .map(|units| std::os::windows::ffi::OsStringExt::from_wide(&units));
    #[cfg(unix)]
    [&b"a\\b.txt"[..], b"caf\xe9.d"]
        .map(|name| std::os::unix::ffi::OsStringExt::from_vec(name.to_vec()))
}

pub fn a_name_that_no_archive_holds_is_left_with_its_source() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let docs = temp.path().join("docs");
        let [file, folder] = names_no_archive_holds();
        let fill = || {
            fs::create_dir_all(docs.join(&folder)).unwrap();
            fs::write(docs.join(&file), b"odd").unwrap();
            fs::write(docs.join(&folder).join("in.txt"), b"in").unwrap();
            fs::write(docs.join("z.txt"), b"z").unwrap();
        };
        fill();
        let odd = [docs.join(&file), docs.join(&folder)];
        let sources = [docs.clone()];
        let check = |case: &str, result, asked: Vec<FailedItem>| {
            let mut names: Vec<_> = asked.iter().map(|item| item.source.clone()).collect();
            names.sort();
            assert_eq!(names, odd, "{case}");
            assert!(asked.iter().all(|item| item.others && !item.retry));
            assert_eq!(left(result).failed, 2, "{case}");
        };
        for name in NEW {
            let archive = temp.path().join(name);
            let (result, asked) = compress(&sources, &archive, |_| FailureAnswer::Skip);
            check(name, result, asked);
            let kept: Vec<_> = content(&archive).into_keys().collect();
            assert_eq!(kept, ["docs/z.txt"], "{name}");
            fs::remove_file(&archive).unwrap();
        }
        for archive in archives(temp.path(), &[("old.txt", b"old")]) {
            for kind in [FileOpType::Copy, FileOpType::Move] {
                let (is_move, case) = (kind == FileOpType::Move, format!("{kind:?} {archive:?}"));
                // Nobody to ask: nothing changes.
                let before = fs::read(&archive).unwrap();
                let op = FileOperation::new(kind.clone(), sources.to_vec(), None, None);
                let op = Arc::new(Mutex::new(op));
                let target = Some(archive.clone());
                FileOperationManager::perform_copy(&op, sources.to_vec(), target, is_move, None)
                    .unwrap_err();
                assert!(fs::read(&archive).unwrap() == before, "{case}");
                let skip = |_: &FailedItem| FailureAnswer::Skip;
                let (result, asked) = asked(kind, &sources, false, skip, |op| {
                    let target = Some(archive.clone());
                    FileOperationManager::perform_copy(op, sources.to_vec(), target, is_move, None)
                });
                check(&case, result, asked);
                let kept: Vec<_> = content(&archive).into_keys().collect();
                assert_eq!(kept, ["docs/z.txt", "old.txt"], "{case}");
                assert_eq!(fs::read(docs.join(&file)).unwrap(), b"odd", "{case}");
                let inside = docs.join(&folder).join("in.txt");
                assert_eq!(fs::read(inside).unwrap(), b"in", "{case}");
                assert_eq!(docs.join("z.txt").exists(), !is_move, "{case}");
                fill();
                let delete = FileOperation::new(FileOpType::Delete, Vec::new(), None, None);
                let member = vec![archive.join("docs")];
                FileOperationManager::perform_delete(&Arc::new(Mutex::new(delete)), member)
                    .unwrap();
            }
        }
    });
}

pub fn no_archive_is_made_of_nothing_nor_without_a_word() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let sources = [temp.path().join("a.txt"), temp.path().join("b.txt")];
        for source in &sources {
            fs::write(source, "text").unwrap();
        }
        let _closed = sources.each_ref().map(|source| Closed::new(source));
        let into = temp.path().join("into");
        fs::create_dir(&into).unwrap();
        for name in NEW {
            let archive = into.join(name);
            let (result, asked) = compress(&sources, &archive, |_| FailureAnswer::Skip);
            assert_eq!((left(result).failed, asked.len()), (2, 2), "{name}");
            // Nobody to ask.
            let op = FileOperation::new(FileOpType::Compress, Vec::new(), None, None);
            let op = Arc::new(Mutex::new(op));
            let alone = sources.to_vec();
            let error = FileOperationManager::perform_compress(&op, alone, Some(archive));
            assert!(!FilesNotGiven::reported_by(&error.unwrap_err()));
            assert_eq!(fs::read_dir(&into).unwrap().count(), 0, "{name}");
        }
    });
}

/// `work` while the source of `folder` fails at its second block, as often as `times`.
fn failing_block<T>(folder: &Path, times: usize, work: impl FnOnce() -> T) -> T {
    let folder = fs::canonicalize(folder).unwrap();
    let (blocks, failures) = (Cell::new(0), Cell::new(0));
    with_hook_for_tests(
        move |stage, read, _| {
            let here = fs::canonicalize(read).is_ok_and(|read| read == folder);
            if stage == Stage::BrokerBeforeSourceRead && here {
                blocks.set(blocks.get() + 1);
                if blocks.get() >= 2 && failures.get() < times {
                    failures.set(failures.get() + 1);
                    return Err(io::Error::other("Bad sector"));
                }
            }
            Ok(())
        },
        work,
    )
}

/// The archive holds a part of the file already: it goes on from there, or is written again.
pub fn no_new_archive_holds_a_part_of_a_file() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let docs = temp.path().join("docs");
        fs::create_dir_all(docs.join("big")).unwrap();
        let big = noise(3, 9 << 20);
        fs::write(docs.join("a.txt"), "first").unwrap();
        fs::write(docs.join("big/data"), &big).unwrap();
        fs::write(docs.join("z.txt"), "last").unwrap();
        let sources = [docs.clone()];
        for name in NEW {
            let archive = temp.path().join(name);
            let (result, asked) = failing_block(&docs.join("big"), 2, || {
                compress(&sources, &archive, |_| FailureAnswer::Retry)
            });
            assert_eq!((result, asked.len()), (Ok(()), 2), "{name}");
            let whole = content(&archive);
            assert_eq!((whole.len(), &whole["docs/big/data"]), (3, &big), "{name}");
            fs::remove_file(&archive).unwrap();
            let (result, asked) = failing_block(&docs.join("big"), usize::MAX, || {
                compress(&sources, &archive, |_| FailureAnswer::Skip)
            });
            let told = left(result);
            assert_eq!((told.failed, told.total, asked.len()), (1, 5, 1), "{name}");
            let kept: Vec<_> = content(&archive).into_keys().collect();
            assert_eq!(kept, ["docs/a.txt", "docs/z.txt"], "{name}");
            fs::remove_file(&archive).unwrap();
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        }
    });
}

/// Archives of `members`, a name that ends with `/` being a folder.
fn archives(folder: &Path, members: &[(&str, &[u8])]) -> [PathBuf; 4] {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    let mut tar = tar::Builder::new(Vec::new());
    let mut seven = sevenz_rust2::ArchiveWriter::create(folder.join("old.7z")).unwrap();
    for (name, data) in members {
        let options = zip::write::SimpleFileOptions::default();
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o755);
        header.set_mtime(1_600_000_000);
        if let Some(name) = name.strip_suffix('/') {
            zip.add_directory(name, options).unwrap();
            header.set_entry_type(tar::EntryType::Directory);
            let entry = sevenz_rust2::ArchiveEntry::new_directory(name);
            seven.push_archive_entry(entry, None::<&[u8]>).unwrap();
        } else {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
            let entry = sevenz_rust2::ArchiveEntry::new_file(name);
            seven.push_archive_entry(entry, Some(*data)).unwrap();
        }
        tar.append_data(&mut header, name, *data).unwrap();
    }
    seven.finish().unwrap();
    let tar = tar.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).unwrap();
    let archives = ["old.zip", "old.7z", "old.tar", "old.tar.gz"].map(|name| folder.join(name));
    fs::write(&archives[0], zip.finish().unwrap().into_inner()).unwrap();
    fs::write(&archives[2], tar).unwrap();
    fs::write(&archives[3], gz.finish().unwrap()).unwrap();
    archives
}

fn extract(
    archive: &Path,
    target: &Path,
    turbo: bool,
    answer: impl FnMut(&FailedItem) -> FailureAnswer + Send + 'static,
) -> (Result<(), String>, Vec<FailedItem>) {
    let sources = vec![archive.to_path_buf()];
    asked(FileOpType::Extract, &sources.clone(), turbo, answer, |op| {
        let result = FileOperationManager::perform_extract(op, sources, Some(target.into()));
        if result.is_ok() {
            let op = op.lock().unwrap();
            assert_eq!(op.processed_files, op.total_files, "{archive:?} {turbo}");
            assert_eq!(op.processed_bytes, op.total_bytes, "{archive:?} {turbo}");
        }
        result
    })
}

pub fn an_extraction_goes_on_without_what_the_user_skips() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        // Two members cannot be both a file and the folder of others.
        let members: [(&str, &[u8]); 6] = [
            ("a", b"file"),
            ("a/b", b"below a file"),
            ("c", b"other"),
            ("c/d/", b""),
            ("c/d/e", b"goes with its folder"),
            ("z", b"last"),
        ];
        for archive in archives(temp.path(), &members) {
            for turbo in [false, true] {
                let target = temp.path().join("target");
                let (result, asked) = extract(&archive, &target, turbo, |_| FailureAnswer::Skip);
                let sources: Vec<_> = asked.iter().map(|item| item.source.clone()).collect();
                // A 7z gives its folders last: too late to take what they hold with them.
                let seven = archive.extension().is_some_and(|it| it == "7z");
                let expected = if seven {
                    &["a/b", "c/d/e", "c/d"][..]
                } else {
                    &["a/b", "c/d"]
                };
                let expected: Vec<_> = expected.iter().map(|name| archive.join(name)).collect();
                assert_eq!(sources, expected, "{archive:?}");
                assert_eq!(asked[0].step, FailedStep::Extraction);
                assert!(asked[0].destination.ends_with("target/a/b"));
                let told = left(result);
                assert_eq!((told.failed, told.total), (expected.len(), 6));
                assert!(told.skipped);
                let given: Vec<_> = files(&target).into_iter().collect();
                let expected = [("a", &b"file"[..]), ("c", b"other"), ("z", b"last")];
                assert_eq!(given.len(), 3, "{archive:?}");
                for ((name, data), expected) in given.iter().zip(expected) {
                    assert_eq!((name.as_str(), data.as_slice()), expected);
                }
                fs::remove_dir_all(&target).unwrap();
            }
            // Nobody to ask: nothing stays, as before.
            let op = FileOperation::new(FileOpType::Extract, Vec::new(), None, None);
            let (op, target) = (Arc::new(Mutex::new(op)), temp.path().join("target"));
            let sources = vec![archive.clone()];
            FileOperationManager::perform_extract(&op, sources, Some(target.clone())).unwrap_err();
            assert!(!target.exists());
        }
    });
}

/// `work` while the end of each extracted file `named` fails as `kind`, `times` in all. Then the
/// files that were completed, in their order.
fn failing_end<T>(
    named: &'static str,
    kind: io::ErrorKind,
    times: usize,
    work: impl FnOnce() -> T,
) -> (T, Vec<String>) {
    let ended = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (failures, seen) = (Cell::new(0), ended.clone());
    let result = with_hook_for_tests(
        move |stage, path, _| {
            if stage == Stage::OutputComplete {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if name == named && failures.get() < times {
                    failures.set(failures.get() + 1);
                    return Err(kind.into());
                }
                seen.borrow_mut().push(name);
            }
            Ok(())
        },
        work,
    );
    let ended = ended.take();
    (result, ended)
}

pub fn a_full_disk_waits_and_nothing_is_extracted_twice() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (one, two) = (noise(1, 300_000), noise(2, 200_000));
        let members: [(&str, &[u8]); 4] = [
            ("one", &one),
            ("sub/two", &two),
            ("three", b"3"),
            ("four", b""),
        ];
        for archive in archives(temp.path(), &members) {
            for turbo in [false, true] {
                let target = temp.path().join("target");
                let ((result, asked), ended) =
                    failing_end("two", io::ErrorKind::StorageFull, 2, || {
                        extract(&archive, &target, turbo, |_| FailureAnswer::Retry)
                    });
                assert_eq!((result, asked.len()), (Ok(()), 2), "{archive:?} {turbo}");
                assert!(!asked[0].others, "the others would not fit either");
                let mut once = ended.clone();
                once.sort();
                assert_eq!(once, ["four", "one", "three", "two"], "{archive:?}");
                let given = files(&target);
                assert_eq!((&given["one"], &given["sub/two"]), (&one, &two));
                assert_eq!(given.len(), 4);
                fs::remove_dir_all(&target).unwrap();
                // The last file fails with what ends the archive.
                let ((result, asked), ended) =
                    failing_end("four", io::ErrorKind::StorageFull, 2, || {
                        extract(&archive, &target, turbo, |_| FailureAnswer::Retry)
                    });
                assert_eq!((result, asked.len()), (Ok(()), 2), "{archive:?} {turbo}");
                assert_eq!(ended.len(), 4);
                fs::remove_dir_all(&target).unwrap();
            }
        }
    });
}

pub fn a_file_refused_at_its_end_leaves_nothing_behind() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let data = noise(1, 300_000);
        let members: [(&str, &[u8]); 3] = [("one", &data), ("two", &data), ("three", b"3")];
        for archive in archives(temp.path(), &members) {
            for turbo in [false, true] {
                let target = temp.path().join("target");
                let denied = io::ErrorKind::PermissionDenied;
                let ((result, asked), _) = failing_end("two", denied, usize::MAX, || {
                    extract(&archive, &target, turbo, |_| FailureAnswer::Skip)
                });
                assert_eq!((left(result).failed, asked.len()), (1, 1), "{archive:?}");
                let given: Vec<_> = files(&target).into_keys().collect();
                assert_eq!(given, ["one", "three"], "{archive:?} {turbo}");
                fs::remove_dir_all(&target).unwrap();
            }
        }
    });
}

pub fn a_name_too_long_for_the_disk_costs_no_other() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let long = "n".repeat(300);
        let members: [(&str, &[u8]); 3] = [("one", b"1"), (&long, b"2"), ("three", b"3")];
        for archive in archives(temp.path(), &members) {
            let target = temp.path().join("target");
            let (result, asked) = extract(&archive, &target, false, |_| FailureAnswer::Skip);
            assert_eq!((left(result).failed, asked.len()), (1, 1), "{archive:?}");
            assert_eq!(files(&target).len(), 2);
            fs::remove_dir_all(&target).unwrap();
            for names in [&["one", "three"][..], &["one", &long, "three"]] {
                fs::create_dir(&target).unwrap();
                let op = operation(FileOpType::Copy);
                let sources: Vec<_> = names.iter().map(|name| archive.join(name)).collect();
                op.lock().unwrap().sources = sources.clone();
                let place = Some(target.clone());
                let result = FileOperationManager::perform_copy(&op, sources, place, false, None);
                match names.len() {
                    2 => assert_eq!(result, Ok(()), "{archive:?}"),
                    _ => assert_eq!(left(result).archived, [(MemberLeft::TooLong, 1)]),
                }
                assert_eq!(
                    files(&target).into_keys().collect::<Vec<_>>(),
                    ["one", "three"]
                );
                fs::remove_dir_all(&target).unwrap();
            }
            // Nothing is taken from an archive that could not be written again.
            let before = fs::read(&archive).unwrap();
            fs::create_dir(&target).unwrap();
            let sources = vec![archive.join("one")];
            let op = operation(FileOpType::Move);
            op.lock().unwrap().sources = sources.clone();
            let place = Some(target.clone());
            let result = FileOperationManager::perform_copy(&op, sources, place, true, None);
            assert!(result.is_err(), "{archive:?}");
            assert_eq!(fs::read(&archive).unwrap(), before);
            assert!(files(&target).is_empty());
            fs::remove_dir_all(&target).unwrap();
        }
    });
}

/// Changes the data of the member `name` of a ZIP, not its headers.
fn damage(archive: &Path, name: &str) {
    let mut bytes = fs::read(archive).unwrap();
    let start = {
        let mut zip = zip::ZipArchive::new(io::Cursor::new(&bytes)).unwrap();
        let start = zip.by_name(name).unwrap().data_start().unwrap();
        start as usize
    };
    for byte in &mut bytes[start + 50_000..][..64] {
        *byte ^= 0x5A;
    }
    fs::write(archive, bytes).unwrap();
}

pub fn a_damaged_member_costs_no_other() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let data = noise(1, 300_000);
        let members: [(&str, &[u8]); 3] = [("one", &data), ("two", &data), ("three", b"3")];
        let [archive, ..] = archives(temp.path(), &members);
        damage(&archive, "two");
        for turbo in [false, true] {
            let target = temp.path().join("target");
            let (result, asked) = extract(&archive, &target, turbo, |_| FailureAnswer::Skip);
            assert_eq!((left(result).failed, asked.len()), (1, 1));
            assert_eq!(asked[0].source, archive.join("two"));
            assert_eq!(asked[0].cause, MEMBER_DAMAGED);
            assert!(asked[0].others && !asked[0].retry);
            let given = files(&target);
            assert_eq!(given.keys().collect::<Vec<_>>(), ["one", "three"]);
            assert_eq!(given["one"], data);
            fs::remove_dir_all(&target).unwrap();
        }
        // Copied out, the others come without a question; the damaged one is told.
        let target = temp.path().join("target");
        for (names, given, failed) in [
            (&["one", "three"][..], &["one", "three"][..], 0),
            (&["one", "two"], &["one"], 1),
        ] {
            fs::create_dir(&target).unwrap();
            let sources: Vec<_> = names.iter().map(|name| archive.join(name)).collect();
            let (result, asked) = asked(
                FileOpType::Copy,
                &sources.clone(),
                false,
                |_| FailureAnswer::Skip,
                |op| {
                    let target = Some(target.clone());
                    FileOperationManager::perform_copy(op, sources, target, false, None)
                },
            );
            assert!(asked.is_empty(), "{asked:?}");
            if failed == 0 {
                assert_eq!(result, Ok(()));
            } else {
                assert_eq!(left(result).archived, [(MemberLeft::Damaged, failed)]);
            }
            assert_eq!(files(&target).into_keys().collect::<Vec<_>>(), given);
            fs::remove_dir_all(&target).unwrap();
        }
        // Moved, nothing leaves an archive that cannot be written again whole.
        fs::create_dir(&target).unwrap();
        let before = fs::read(&archive).unwrap();
        let (result, _) = asked(
            FileOpType::Move,
            &[archive.join("one")],
            false,
            |_| FailureAnswer::Skip,
            |op| {
                let (sources, target) = (vec![archive.join("one")], Some(target.clone()));
                FileOperationManager::perform_copy(op, sources, target, true, None)
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&archive).unwrap(), before);
        assert!(files(&target).is_empty());
    });
}

/// A copy of files into an archive, then a move, whose source `closed` cannot be read.
pub fn files_enter_an_archive_without_those_that_cannot_be_read() {
    native(|| {
        for moved in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let folder = temp.path().join("in");
            fs::create_dir(&folder).unwrap();
            let names = ["a.txt", "closed.txt", "z.txt"];
            for name in names {
                fs::write(folder.join(name), name).unwrap();
            }
            let closed = Closed::new(&folder.join("closed.txt"));
            let old: [(&str, &[u8]); 1] = [("old.txt", b"old")];
            for archive in archives(temp.path(), &old) {
                for name in names.iter().filter(|name| **name != "closed.txt") {
                    fs::write(folder.join(name), name).unwrap();
                }
                let kind = if moved {
                    FileOpType::Move
                } else {
                    FileOpType::Copy
                };
                let sources: Vec<_> = names.iter().map(|name| folder.join(name)).collect();
                let (result, asked) = asked(
                    kind,
                    &sources.clone(),
                    false,
                    |_| FailureAnswer::Skip,
                    |op| {
                        let target = Some(archive.clone());
                        FileOperationManager::perform_copy(op, sources, target, moved, None)
                    },
                );
                assert_eq!((left(result).failed, asked.len()), (1, 1), "{archive:?}");
                assert_eq!(asked[0].source, folder.join("closed.txt"));
                // Not the private folder it goes through.
                assert_eq!(asked[0].destination, archive.join("closed.txt"));
                let held: Vec<_> = content(&archive).into_keys().collect();
                assert_eq!(held, ["a.txt", "old.txt", "z.txt"], "{archive:?}");
                // What was left out stays, whatever became of the others.
                let stay = fs::read_dir(&folder).unwrap().count();
                assert_eq!(stay, if moved { 1 } else { 3 }, "{archive:?}");
                assert!(folder.join("closed.txt").exists());
            }
            drop(closed);
        }
    });
}

/// A file its folder does not give up, until it is dropped.
struct Kept {
    /// Windows removes no program that runs.
    #[cfg(windows)]
    program: std::process::Child,
    #[cfg(unix)]
    folder: PathBuf,
}

impl Kept {
    #[cfg(windows)]
    fn new(file: &Path) -> Self {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let program = std::process::Command::new(file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        Self { program }
    }
    #[cfg(unix)]
    fn new(file: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let folder = file.parent().unwrap().to_path_buf();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        Self { folder }
    }
}

impl Drop for Kept {
    #[cfg(windows)]
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
    #[cfg(unix)]
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.folder, fs::Permissions::from_mode(0o755));
    }
}

/// Moves `source` into `archive` while its folder keeps it, `meanwhile` acting during the
/// question, before the answer.
fn enter_kept(
    source: &Path,
    archive: &Path,
    answer: FailureAnswer,
    mut meanwhile: impl FnMut() + Send + 'static,
) -> (Result<(), String>, Vec<FailedItem>) {
    let kept = Arc::new(Mutex::new(None));
    let (keeping, file) = (kept.clone(), source.to_path_buf());
    let mut keeps = true;
    let sources = vec![source.to_path_buf()];
    with_hook_for_tests(
        move |stage, first, _| {
            // Once it is copied: the new archive is published, or being written.
            let copied = match stage {
                Stage::BeforeBackupRemoval => cfg!(windows),
                Stage::BrokerBeforeSourceRead => cfg!(unix) && first.is_dir(),
                _ => false,
            };
            if copied && std::mem::take(&mut keeps) {
                *keeping.lock().unwrap() = Some(Kept::new(&file));
            }
            Ok(())
        },
        || {
            asked(
                FileOpType::Move,
                &sources.clone(),
                false,
                move |item| {
                    assert_eq!(item.step, FailedStep::Removal);
                    kept.lock().unwrap().take();
                    meanwhile();
                    // Found changed, it cannot be tried again.
                    if item.retry {
                        answer
                    } else {
                        FailureAnswer::Skip
                    }
                },
                |op| {
                    let target = Some(archive.to_path_buf());
                    FileOperationManager::perform_copy(op, sources, target, true, None)
                },
            )
        },
    )
}

/// A program on Windows, which a running one of keeps in its folder.
fn moved_content() -> Vec<u8> {
    #[cfg(windows)]
    return fs::read(std::env::var_os("ComSpec").unwrap()).unwrap();
    #[cfg(unix)]
    b"moved".to_vec()
}

/// The archive may leave, or be written, for as long as the question lasts.
pub fn a_source_stays_when_its_archive_left_during_the_question() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("in");
        fs::create_dir(&folder).unwrap();
        let source = folder.join("moved.exe");
        let whole = moved_content();
        for answer in [FailureAnswer::Retry, FailureAnswer::Skip] {
            for change in ["removed", "replaced", "written"] {
                for archive in archives(temp.path(), &[("old.txt", b"old")]) {
                    fs::write(&source, &whole).unwrap();
                    let (place, done) = (archive.clone(), Arc::new(AtomicBool::new(false)));
                    let changed = done.clone();
                    let (result, asked) = enter_kept(&source, &archive, answer, move || {
                        let other = place.with_extension("other");
                        let result = match change {
                            "removed" => fs::remove_file(&place),
                            "replaced" => {
                                fs::write(&other, b"other").unwrap();
                                fs::rename(&other, &place)
                            }
                            _ => fs::OpenOptions::new()
                                .append(true)
                                .open(&place)
                                .and_then(|mut file| file.write_all(b"other")),
                        };
                        let _ = fs::remove_file(other);
                        changed.store(result.is_ok(), Ordering::Release);
                    });
                    let case = format!("{answer:?} {change} {archive:?}");
                    // Windows may hold the program a little after its end: asked again.
                    let once = asked.len() == 1 || cfg!(windows) && asked.len() > 1;
                    assert!(once, "{case}");
                    if done.load(Ordering::Acquire) {
                        assert_eq!(left(result).failed, 1, "{case}");
                        assert_eq!(fs::read(&source).unwrap(), whole, "{case}");
                    } else {
                        // Windows lets nobody change it meanwhile.
                        assert!(cfg!(windows), "{case}");
                        let retried = answer == FailureAnswer::Retry;
                        assert_eq!(result.is_ok(), retried, "{case}");
                        assert_eq!(source.exists(), !retried, "{case}");
                        assert_eq!(content(&archive)["moved.exe"], whole, "{case}");
                    }
                    let _ = fs::remove_file(&source);
                }
            }
        }
    });
}

pub fn a_source_written_during_the_question_stays() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("in");
        fs::create_dir(&folder).unwrap();
        let source = folder.join("moved.exe");
        let whole = moved_content();
        for archive in archives(temp.path(), &[("old.txt", b"old")]) {
            fs::write(&source, &whole).unwrap();
            let (place, done) = (source.clone(), Arc::new(AtomicBool::new(false)));
            let changed = done.clone();
            let (result, _) = enter_kept(&source, &archive, FailureAnswer::Retry, move || {
                let written = fs::write(&place, b"new text").is_ok();
                changed.fetch_or(written, Ordering::AcqRel);
            });
            if done.load(Ordering::Acquire) {
                assert_eq!(fs::read(&source).unwrap(), b"new text", "{archive:?}");
                assert_eq!(left(result).failed, 1, "{archive:?}");
            } else {
                assert!(cfg!(windows), "{archive:?}");
                assert_eq!(result, Ok(()));
                assert!(!source.exists());
            }
            assert_eq!(content(&archive)["moved.exe"], whole, "{archive:?}");
            let _ = fs::remove_file(&source);
        }
    });
}

/// With Turbo, a file is known to have failed once the next members are already told damaged.
pub fn a_file_that_fails_late_is_not_told_as_damaged() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let data = noise(1, 100_000);
        let damaged = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let mut members: Vec<(&str, &[u8])> = vec![("one", &data), ("two", &data)];
        members.extend(damaged.map(|name| (name, &data[..])));
        members.push(("last", b"last"));
        let [archive, ..] = archives(temp.path(), &members);
        for name in damaged {
            damage(&archive, name);
        }
        for turbo in [false, true] {
            let target = temp.path().join("target");
            fs::create_dir(&target).unwrap();
            let sources: Vec<_> = members.iter().map(|(name, _)| archive.join(name)).collect();
            let copy = || {
                asked(
                    FileOpType::Copy,
                    &sources.clone(),
                    turbo,
                    |_| FailureAnswer::Skip,
                    |op| {
                        let place = Some(target.clone());
                        FileOperationManager::perform_copy(op, sources.clone(), place, false, None)
                    },
                )
            };
            let failing = |stage, path: &Path, _: &Path| {
                if stage == Stage::OutputComplete && path.ends_with("two") {
                    return Err(io::Error::other("The disk failed"));
                }
                Ok(())
            };
            let (result, _) = with_hook_for_tests(failing, copy);
            let error = result.unwrap_err();
            assert!(error.contains("The disk failed"), "{turbo}: {error}");
            assert!(files(&target).is_empty());
            let (result, _) = copy();
            assert_eq!(left(result).archived, [(MemberLeft::Damaged, 8)]);
            fs::remove_dir_all(&target).unwrap();
        }
    });
}

/// Moves `source` to `target`, `act` being called before each block the new archive reads.
fn moved_meanwhile(
    source: PathBuf,
    target: &Path,
    mut act: impl FnMut() + 'static,
) -> Result<(), String> {
    with_hook_for_tests(
        move |stage, _, _| {
            if stage == Stage::BrokerBeforeSourceRead {
                act();
            }
            Ok(())
        },
        || {
            let op = operation(FileOpType::Move);
            op.lock().unwrap().sources = vec![source.clone()];
            let place = Some(target.to_path_buf());
            FileOperationManager::perform_copy(&op, vec![source], place, true, None)
        },
    )
}

/// Writing an archive again may last: what left or changed meanwhile is not lost.
pub fn what_a_move_copied_is_checked_again_once_the_archive_is_written() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let members: [(&str, &[u8]); 2] = [("moved", b"moved"), ("old", b"old")];
        for archive in archives(temp.path(), &members) {
            let target = temp.path().join("target");
            fs::create_dir(&target).unwrap();
            let copy = target.join("moved");
            let gone = Rc::new(Cell::new(false));
            let left = gone.clone();
            let result = moved_meanwhile(archive.join("moved"), &target, move || {
                left.set(left.get() || fs::remove_file(&copy).is_ok());
            });
            if gone.get() {
                result.unwrap_err();
                assert_eq!(content(&archive).len(), 2, "{archive:?}");
            } else {
                // Windows lets nobody remove it.
                assert!(cfg!(windows), "{archive:?}");
                assert_eq!(result, Ok(()));
                assert_eq!(files(&target)["moved"], b"moved", "{archive:?}");
            }
            fs::remove_dir_all(&target).unwrap();

            let source = temp.path().join("entering");
            fs::write(&source, "text 0").unwrap();
            // Also written before it is copied, as the archive is read first.
            let place = source.clone();
            let (last, mut count) = (Rc::new(Cell::new(0)), 0);
            let written = last.clone();
            let _ = moved_meanwhile(source.clone(), &archive, move || {
                count += 1;
                if fs::write(&place, format!("text {count}")).is_ok() {
                    written.set(count);
                }
            });
            let last = format!("text {}", last.get()).into_bytes();
            if source.exists() {
                assert_eq!(fs::read(&source).unwrap(), last, "{archive:?}");
                fs::remove_file(&source).unwrap();
            } else {
                assert!(cfg!(windows), "{archive:?}");
                assert_eq!(content(&archive)["entering"], last, "{archive:?}");
            }
        }
    });
}

/// Two archives would be mixed, and a TAR has no checksum to tell.
pub fn an_archive_written_during_the_question_is_not_read_any_further() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (first, second) = (noise(1, 300_000), noise(2, 3_000_000));
        let members: [(&str, &[u8]); 2] = [("one", &first), ("two", &second)];
        for archive in archives(temp.path(), &members) {
            let target = temp.path().join("target");
            let written = Arc::new(AtomicBool::new(false));
            let (place, changed) = (archive.clone(), written.clone());
            let ((result, asked), _) = failing_end("one", io::ErrorKind::Other, 1, || {
                extract(&archive, &target, false, move |item| {
                    if !item.source.ends_with("one") {
                        return FailureAnswer::Skip;
                    }
                    let mut bytes = fs::read(&place).unwrap();
                    let middle = bytes.len() / 2;
                    bytes[middle] ^= 0xFF;
                    changed.store(fs::write(&place, bytes).is_ok(), Ordering::Release);
                    FailureAnswer::Retry
                })
            });
            assert_eq!(asked.len(), 1, "{archive:?}");
            if written.load(Ordering::Acquire) {
                let error = result.unwrap_err();
                let conflict = oxyde_core::models::error::ArchiveSourceConflict;
                assert_eq!(error, conflict.to_string(), "{archive:?}");
                assert!(!target.exists(), "{archive:?}");
            } else {
                assert!(cfg!(windows), "{archive:?}");
                assert_eq!(result, Ok(()));
                assert_eq!(files(&target)["two"], second);
                fs::remove_dir_all(&target).unwrap();
            }
        }
    });
}

/// What entered is held until its former archive is written without it.
pub fn a_member_moved_between_archives_replaces_the_one_there() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let places = ["from", "to"].map(|name| temp.path().join(name));
        for place in &places {
            fs::create_dir(place).unwrap();
        }
        let from = archives(&places[0], &[("a", b"new a"), ("b", b"new b"), ("c", b"c")]);
        let to = archives(&places[1], &[("a", b"old a"), ("z", b"z")]);
        for (from, to) in from.iter().zip(&to) {
            let result = move_over(&["a", "b"].map(|name| from.join(name)), to);
            assert_eq!(result, Ok(()), "{from:?}");
            assert_eq!(content(from).into_keys().collect::<Vec<_>>(), ["c"]);
            let entered = content(to);
            assert_eq!(entered.keys().collect::<Vec<_>>(), ["a", "b", "z"]);
            assert_eq!(
                (&entered["a"], &entered["b"]),
                (&b"new a".to_vec(), &b"new b".to_vec())
            );
        }
    });
}

/// Those of the archive, written again, are not those of the move.
pub fn a_move_out_counts_what_it_moved() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let members: [(&str, &[u8]); 4] = [("a", b"a"), ("b", b"b"), ("c", b"c"), ("keep", b"k")];
        let closed = temp.path().join("closed.txt");
        fs::write(&closed, "closed").unwrap();
        let _closed = Closed::new(&closed);
        for archive in archives(temp.path(), &members) {
            let target = tempfile::tempdir().unwrap();
            let mut sources = ["a", "b", "c"].map(|name| archive.join(name)).to_vec();
            sources.push(closed.clone());
            let kind = FileOpType::Move;
            let ((result, counted), asked) = asked(
                kind,
                &sources.clone(),
                false,
                |_| FailureAnswer::Skip,
                |op| {
                    let target = Some(target.path().to_path_buf());
                    let result =
                        FileOperationManager::perform_copy(op, sources, target, true, None);
                    let op = op.lock().unwrap();
                    (result, (op.processed_files, op.total_files))
                },
            );
            let told = left(result);
            let what = format!("{archive:?}");
            assert_eq!((told.failed, told.total, asked.len()), (1, 4, 1), "{what}");
            assert_eq!(counted, (3, 4), "{what}");
            assert_eq!(files(target.path()).len(), 3, "{what}");
            let kept: Vec<_> = content(&archive).into_keys().collect();
            assert_eq!(kept, ["keep"], "{what}");
        }
    });
}

/// Gives `file` another date, which Windows allows while a program reads it.
fn dated(file: &Path, date: std::time::SystemTime) {
    let mut options = fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        options.access_mode(FILE_WRITE_ATTRIBUTES);
    }
    #[cfg(unix)]
    options.read(true);
    options.open(file).unwrap().set_modified(date).unwrap();
}

/// What a program does to `archive` during a question: with `written`, another byte under the
/// former date, or else only another date. False where the system refused it.
fn touched(archive: &Path, written: bool) -> bool {
    let date = fs::metadata(archive).unwrap().modified().unwrap();
    if !written {
        dated(archive, date - Duration::from_secs(3600));
        return true;
    }
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        let changed = || fs::metadata(archive).map(|it| (it.ctime(), it.ctime_nsec()));
        let before = changed().unwrap();
        move || changed().unwrap() != before
    };
    #[cfg(windows)]
    let changed = || true;
    let mut bytes = fs::read(archive).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xFF;
    let done = fs::write(archive, bytes).is_ok();
    // A person takes longer than one tick of the clock of the file system.
    loop {
        dated(archive, date);
        if changed() {
            return done;
        }
    }
}

/// Windows lets nobody write to it, so that another date is no other content. Elsewhere it is
/// taken for one: nothing is lost.
pub fn an_archive_dated_during_the_question_is_refused_outside_windows() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("in");
        fs::create_dir(&folder).unwrap();
        let source = folder.join("moved.exe");
        let (first, second) = (noise(1, 300_000), noise(2, 3_000_000));
        let members: [(&str, &[u8]); 2] = [("one", &first), ("two", &second)];
        for written in [false, true] {
            for archive in archives(temp.path(), &members) {
                let case = format!("{written} {archive:?}");
                let target = temp.path().join("target");
                let place = archive.clone();
                let ((result, asked), _) = failing_end("one", io::ErrorKind::Other, 1, || {
                    extract(&archive, &target, false, move |item| {
                        if !item.source.ends_with("one") {
                            return FailureAnswer::Skip;
                        }
                        assert_eq!(touched(&place, written), cfg!(unix) || !written);
                        FailureAnswer::Retry
                    })
                });
                assert_eq!(asked.len(), 1, "{case}");
                if cfg!(unix) {
                    let conflict = oxyde_core::models::error::ArchiveSourceConflict;
                    assert_eq!(result, Err(conflict.to_string()), "{case}");
                    assert!(!target.exists(), "{case}");
                } else {
                    assert_eq!(result, Ok(()), "{case}");
                    assert_eq!(files(&target)["two"], second, "{case}");
                    fs::remove_dir_all(&target).unwrap();
                }
            }
            for archive in archives(temp.path(), &members[..1]) {
                let case = format!("{written} {archive:?}");
                fs::write(&source, moved_content()).unwrap();
                let place = archive.clone();
                let (result, asked) =
                    enter_kept(&source, &archive, FailureAnswer::Retry, move || {
                        touched(&place, written);
                    });
                assert!(!asked.is_empty(), "{case}");
                assert_eq!(source.exists(), cfg!(unix), "{case}");
                if cfg!(unix) {
                    let left = left(result);
                    let gone = oxyde_core::models::error::MOVED_COPY_GONE;
                    assert_eq!(left.failed, 1, "{case}");
                    assert!(left.first.contains(gone), "{case}: {}", left.first);
                    assert_eq!(fs::read(&source).unwrap(), moved_content(), "{case}");
                } else {
                    assert_eq!(result, Ok(()), "{case}");
                    assert_eq!(content(&archive)["moved.exe"], moved_content(), "{case}");
                }
                let _ = fs::remove_file(&source);
            }
        }
    });
}

/// The archive written then is not the one Oxyde made, although it has its name.
#[cfg(unix)]
pub fn a_source_stays_when_its_archive_was_written_as_it_was_published() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("moved");
        for archive in archives(temp.path(), &[("old.txt", b"old")]) {
            fs::write(&source, b"moved").unwrap();
            let sources = vec![source.clone()];
            let writes = |stage, archive: &Path, _: &Path| {
                if stage == Stage::BeforeBackupRemoval {
                    let mut file = fs::OpenOptions::new().append(true).open(archive)?;
                    file.write_all(b"other")?;
                }
                Ok(())
            };
            let (result, asked) = with_hook_for_tests(writes, || {
                asked(
                    FileOpType::Move,
                    &sources.clone(),
                    false,
                    |_| FailureAnswer::Skip,
                    |op| {
                        let place = Some(archive.clone());
                        FileOperationManager::perform_copy(op, sources, place, true, None)
                    },
                )
            });
            assert!(asked.is_empty(), "{archive:?}");
            assert_eq!(left(result).failed, 1, "{archive:?}");
            assert_eq!(fs::read(&source).unwrap(), b"moved", "{archive:?}");
            assert!(fs::read(&archive).unwrap().ends_with(b"other"));
        }
    });
}

/// Moves `sources` to `target`, replacing those there.
fn move_over(sources: &[PathBuf], target: &Path) -> Result<(), String> {
    let replace = oxyde_platform_api::models::ConflictAction::Replace;
    let name = |source: &PathBuf| source.to_str().unwrap().to_owned();
    let decisions = sources.iter().map(|source| (name(source), replace));
    let op = operation(FileOpType::Move);
    op.lock().unwrap().sources = sources.to_vec();
    let (place, decisions) = (Some(target.to_path_buf()), Some(decisions.collect()));
    FileOperationManager::perform_copy(&op, sources.to_vec(), place, true, decisions)
}

/// It identifies a file by its entry in its folder, which changes with its name.
#[cfg(windows)]
pub fn files_move_through_archives_on_exfat() {
    native(|| {
        let volume = std::env::var_os("OXYDE_TEST_EXFAT").expect("set OXYDE_TEST_EXFAT");
        let temp = tempfile::tempdir_in(volume).unwrap();
        let places = ["from", "to"].map(|name| temp.path().join(name));
        for place in &places {
            fs::create_dir(place).unwrap();
        }
        let from = archives(
            &places[0],
            &[("a", b"new a"), ("sub/b", b"new b"), ("c", b"c")],
        );
        let to = archives(&places[1], &[("a", b"old a"), ("z", b"z")]);
        for (from, to) in from.iter().zip(&to) {
            let folder = temp.path().join("folder");
            fs::create_dir_all(folder.join("deep/empty")).unwrap();
            fs::write(folder.join("deep/one"), "one").unwrap();
            let file = temp.path().join("z");
            fs::write(&file, "new z").unwrap();
            let result = move_over(&[file.clone(), folder.clone()], from);
            assert_eq!(result, Ok(()), "{from:?}");
            assert!(!file.exists() && !folder.exists(), "{from:?}");
            let members = content(from).into_keys().collect::<Vec<_>>();
            assert_eq!(members, ["a", "c", "folder/deep/one", "sub/b", "z"]);

            let result = move_over(&["a", "sub", "z"].map(|name| from.join(name)), to);
            assert_eq!(result, Ok(()), "{to:?}");
            let members = content(from).into_keys().collect::<Vec<_>>();
            assert_eq!(members, ["c", "folder/deep/one"], "{from:?}");
            let entered = content(to);
            assert_eq!(entered.keys().collect::<Vec<_>>(), ["a", "sub/b", "z"]);
            assert_eq!(entered["a"], b"new a", "{to:?}");

            let out = temp.path().join("out");
            fs::create_dir(&out).unwrap();
            fs::write(out.join("a"), "older a").unwrap();
            let result = move_over(&["a", "sub"].map(|name| to.join(name)), &out);
            assert_eq!(result, Ok(()), "{to:?}");
            assert_eq!(files(&out)["a"], b"new a", "{to:?}");
            assert_eq!(files(&out).len(), 2, "{to:?}");
            assert_eq!(content(to).into_keys().collect::<Vec<_>>(), ["z"]);
            fs::remove_dir_all(&out).unwrap();
            let (result, _) = extract(from, &out, true, |_| FailureAnswer::Skip);
            assert_eq!(result, Ok(()), "{from:?}");
            assert_eq!(files(&out).len(), 2, "{from:?}");
            fs::remove_dir_all(&out).unwrap();
        }
        // Those already published are put back as they were.
        let group = [&from[0], &from[1], &to[0]];
        let before = group.map(|archive| fs::read(archive).unwrap());
        let refusing = |stage, archive: &Path, _: &Path| {
            if stage == Stage::AfterBackup && archive.ends_with("from/old.zip") {
                return Err(io::Error::other("the last archive is refused"));
            }
            Ok(())
        };
        let sources = [from[0].join("c"), from[1].join("folder")];
        let result = with_hook_for_tests(refusing, || move_over(&sources, &to[0]));
        assert!(result.unwrap_err().contains("the last archive is refused"));
        let after = group.map(|archive| fs::read(archive).unwrap());
        assert_eq!(after, before);
        for name in ["from", "to"] {
            // Neither a former archive nor a temporary one.
            assert_eq!(fs::read_dir(temp.path().join(name)).unwrap().count(), 4);
        }
        let source = temp.path().join("moved.exe");
        for (answer, archive) in [FailureAnswer::Retry, FailureAnswer::Skip].iter().zip(&to) {
            fs::write(&source, moved_content()).unwrap();
            let (result, asked) = enter_kept(&source, archive, *answer, || {});
            assert!(!asked.is_empty(), "{answer:?}");
            let retried = *answer == FailureAnswer::Retry;
            assert_eq!((result.is_ok(), source.exists()), (retried, !retried));
            assert_eq!(content(archive)["moved.exe"], moved_content());
        }
    });
}
