//! One file copied out of an archive: decoded alone when a kept index tells that it may be, out of
//! a view of the whole archive otherwise. Both leave the same file, tell the same and count the
//! same.
use super::*;
use oxyde_archive::commands::archive::list_archive_contents;
use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
use oxyde_core::models::file_entry::{ConflictAction, ConflictEntry};
use oxyde_fs::systems::file_ops::FileOperation;
use oxyde_platform_api::platform::platform;
use std::collections::HashMap;
use std::sync::{atomic::AtomicUsize, Arc, Mutex};

/// Past the step of a file system's clock, before which no index is kept.
fn settle() {
    std::thread::sleep(std::time::Duration::from_millis(2_100));
}

/// Runs `action`, and counts the files decoded meanwhile.
fn decoded<T>(action: impl FnOnce() -> T) -> (T, usize) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let result = with_hook_for_tests(
        move |stage, _, _| {
            if stage == Stage::OutputComplete {
                seen.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        },
        action,
    );
    (result, count.load(Ordering::Relaxed))
}

/// What is on the disk: names, contents, dates, rights and marks of origin.
fn on_disk(folder: &Path) -> Vec<String> {
    let mut items: Vec<_> = walkdir::WalkDir::new(folder)
        .min_depth(1)
        .into_iter()
        .map(|item| {
            let item = item.unwrap();
            let metadata = item.metadata().unwrap();
            #[cfg(unix)]
            let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions());
            #[cfg(windows)]
            let mode = std::os::windows::fs::MetadataExt::file_attributes(&metadata);
            let content = metadata.is_file().then(|| fs::read(item.path()).unwrap());
            let origin = platform().read_file_provenance(item.path()).unwrap();
            // A copy without a date of its own has that of the copy.
            let recent =
                |time: std::time::SystemTime| time.elapsed().is_ok_and(|age| age.as_secs() < 3600);
            let date = metadata.modified().unwrap();
            let date = (!recent(date)).then_some(date);
            format!("{:?} {date:?} {mode:o} {origin:?} {content:?}", item.path())
        })
        .collect();
    items.sort();
    items
}

/// All that `copy` leaves and tells of the member `name`, on the disk and in the operation.
fn outcome(
    archive: &Path,
    name: &str,
    target: &Path,
    answer: Option<ConflictAction>,
) -> (String, usize) {
    fs::create_dir(target).unwrap();
    if answer.is_some() {
        fs::write(target.join(Path::new(name).file_name().unwrap()), "here").unwrap();
    }
    let source = archive.join(name);
    let op = operation(FileOpType::Copy);
    op.lock().unwrap().sources = vec![source.clone()];
    let answers =
        answer.map(|answer| HashMap::from([(source.to_string_lossy().into_owned(), answer)]));
    let (result, files) = decoded(|| {
        let target = Some(target.to_path_buf());
        FileOperationManager::perform_copy(&op, vec![source], target, false, answers)
    });
    let told = {
        let op = op.lock().unwrap();
        let outcomes: BTreeMap<_, _> = op.item_outcomes.iter().collect();
        format!(
            "{result:?} {outcomes:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            (op.processed_files, op.total_files),
            (op.processed_bytes, op.total_bytes),
            (&op.created_files, &op.created_dirs, &op.overwritten_files),
            (&op.copied_file_hashes, &op.copied_files),
            (&op.archived_left, op.leaves_out()),
            op.destination,
        )
    };
    // The view an error names is never the same.
    let (prefix, random) = if cfg!(windows) {
        (".oxyde-work-", 36)
    } else {
        (".tmp", 6)
    };
    let told = match told.split_once(prefix) {
        Some((before, after)) => format!("{before}{}", &after[random..]),
        None => told,
    };
    let all = format!("{told} {:#?}", on_disk(target));
    fs::remove_dir_all(target).unwrap();
    (all, files)
}

/// Copies `name` out of `archive` without an index, then with one. How many files were decoded
/// each time.
#[track_caller]
fn both(
    archive: &Path,
    name: &str,
    target: &Path,
    answer: Option<ConflictAction>,
) -> (usize, usize) {
    let known = oxyde_archive::utils::archive_password::for_archive(archive);
    let keep = |known: &Option<ArchiveSecret>| {
        forget(archive);
        if let Some(secret) = known {
            remember(archive, secret.clone());
        }
    };
    keep(&known);
    let (whole, files) = outcome(archive, name, target, answer);
    keep(&known);
    // A name given twice, or a password that is missing, leaves no index.
    let _ = list_archive_contents(archive.to_string_lossy().into_owned(), String::new());
    let (alone, one) = outcome(archive, name, target, answer);
    assert_eq!(whole, alone, "{archive:?} {name}");
    (files, one)
}

fn members() -> Vec<Item> {
    let large: &'static str = Box::leak("large ".repeat(40_000).into_boxed_str());
    vec![
        Folder("docs/"),
        File("first.txt", "first"),
        File("docs/a.txt", "content of a"),
        File("docs/empty.txt", ""),
        File("docs/large.txt", large),
        File("docs/deep/note.txt", "deep"),
        link("docs/link.txt", "a.txt"),
        Hard("docs/hard.txt", "docs/a.txt"),
        File("last.txt", "last"),
    ]
}

pub fn one_file_decoded_alone_is_the_one_of_the_whole_archive() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        let archives = every_format(temp.path(), &members());
        #[cfg(windows)]
        for archive in &archives {
            platform()
                .write_file_provenance(archive, b"[ZoneTransfer]\r\nZoneId=3\r\n")
                .unwrap();
        }
        settle();
        for archive in &archives {
            for name in [
                "first.txt",
                "docs/a.txt",
                "docs/empty.txt",
                "docs/large.txt",
            ] {
                let (files, one) = both(archive, name, &target, None);
                assert!(files >= 6, "{archive:?} {files}");
                assert_eq!(one, 1, "{archive:?} {name}");
            }
            let deep = both(archive, "docs/deep/note.txt", &target, None);
            assert_eq!(deep.1, 1, "{archive:?}");
            use ConflictAction::{KeepBoth, Replace, Skip};
            for answer in [Replace, KeepBoth, Skip] {
                let (_, one) = both(archive, "docs/a.txt", &target, Some(answer));
                assert_eq!(one, 1, "{archive:?}");
            }
            // What is not an ordinary file takes the whole archive, as does what is not there.
            for name in ["docs/link.txt", "docs/hard.txt", "docs", "absent.txt"] {
                let (files, one) = both(archive, name, &target, None);
                assert_eq!(files, one, "{archive:?} {name}");
            }
        }
    });
}

/// Whether the index of such an archive is kept or not, the last member is the one of both.
pub fn one_file_whose_name_is_repeated_is_the_last_member() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        let extensions = ["zip", "tar", "7z", "tar.gz"];
        let archives = extensions.map(|extension| temp.path().join(format!("twice.{extension}")));
        for archive in &archives {
            let items = [
                File("0.txt", "0"),
                File("a.txt", "first"),
                File("b.txt", "b"),
            ];
            write_repeated(archive, &items);
        }
        settle();
        for archive in &archives {
            for name in ["a.txt", "b.txt"] {
                both(archive, name, &target, None);
            }
        }
    });
}

/// The bytes of `text` in `archive`, which stores it, changed.
fn damage(archive: &Path, text: &str) {
    let mut bytes = fs::read(archive).unwrap();
    let length = text.len();
    let at = bytes
        .windows(length)
        .position(|part| part == text.as_bytes());
    bytes[at.unwrap()] ^= 1;
    fs::write(archive, bytes).unwrap();
}

fn stored(path: &Path, items: &[(&str, &str)], password: Option<&str>) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in items {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let locked = password.filter(|_| !name.starts_with("clear"));
        match locked {
            Some(password) => {
                let options = options.with_aes_encryption(zip::AesMode::Aes256, password);
                zip.start_file(*name, options).unwrap();
            }
            None => zip.start_file(*name, options).unwrap(),
        }
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// What fails is told by the view of the whole archive, whatever the index said before.
pub fn one_file_that_fails_alone_is_told_as_ever() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        let path = |name: &str| temp.path().join(name);
        let long: &'static str = Box::leak(format!("{}.txt", "n".repeat(300)).into_boxed_str());
        stored(
            &path("damaged.zip"),
            &[
                ("good.txt", "good content"),
                ("bad.txt", "bad content"),
                ("other.txt", "other content"),
                (long, "long"),
            ],
            None,
        );
        damage(&path("damaged.zip"), "bad content");
        write_tar(
            &path("damaged.tar"),
            &[File("good.txt", "good"), File("bad.txt", "bad")],
        );
        let mut bytes = fs::read(path("damaged.tar")).unwrap();
        bytes.truncate(1500);
        fs::write(path("damaged.tar"), bytes).unwrap();
        // A file takes the place of a folder that another member needs.
        let places = [
            File("a", "file"),
            File("a/b.txt", "below"),
            File("c.txt", "c"),
        ];
        write_tar(&path("places.tar"), &places);
        stored(
            &path("locked.zip"),
            &[("clear.txt", "clear"), ("note.txt", "secret")],
            Some("right"),
        );
        settle();
        let (files, one) = both(&path("damaged.zip"), "good.txt", &target, None);
        assert!(files > 1 && one == 1, "{files} {one}");
        for name in ["bad.txt", long] {
            both(&path("damaged.zip"), name, &target, None);
        }
        both(&path("damaged.tar"), "good.txt", &target, None);
        for name in ["a", "a/b.txt"] {
            both(&path("places.tar"), name, &target, None);
        }
        // Only what concerns the file itself stops it.
        let (told, one) = outcome(&path("places.tar"), "c.txt", &target, None);
        assert!(told.starts_with("Ok(") && one == 1, "{told}");
        // Also for a member in clear, the archive asks for its password.
        let locked = path("locked.zip");
        for password in [None, Some("wrong"), Some("right")] {
            if let Some(password) = password {
                remember(&locked, ArchiveSecret::new(password.into()).unwrap());
            }
            for name in ["clear.txt", "note.txt"] {
                let (_, one) = both(&locked, name, &target, None);
                assert!(one == 1 || password != Some("right"), "{name}");
            }
        }
        forget(&locked);
    });
}

/// Alone or not, a file that the end of its archive does not prove is told so, and replaces none.
pub fn one_file_of_an_archive_damaged_at_its_end_is_told_unverified() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        let archive = temp.path().join("cut.tar.gz");
        write_tar_gz(&archive, &members());
        let mut bytes = fs::read(&archive).unwrap();
        bytes.truncate(bytes.len() - 2);
        fs::write(&archive, bytes).unwrap();
        settle();
        use ConflictAction::{KeepBoth, Replace, Skip};
        for answer in [None, Some(KeepBoth), Some(Skip)] {
            let (files, one) = both(&archive, "docs/a.txt", &target, answer);
            assert!(files > 1 && one == 1, "{files} {one} {answer:?}");
            let (told, _) = outcome(&archive, "docs/a.txt", &target, answer);
            assert!(told.starts_with("Err(\"Files not given: "), "{told}");
        }
        // What was read before the refusal is all that differs.
        for known in [true, false] {
            if !known {
                forget(&archive);
            }
            let (told, files) = outcome(&archive, "docs/a.txt", &target, Some(Replace));
            assert_eq!(files == 1, known, "{files}");
            assert!(told.contains("[archive-unverified]"), "{told}");
            assert!(told.contains(&format!("{:?}", Some(b"here"))), "{told}");
        }
    });
}

/// A copy may be paused for hours: a file opened meanwhile, of any archive, does not wait for it.
pub fn one_file_decoded_alone_leaves_others_to_open() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let [target, export] = ["target", "export"].map(|name| {
            let folder = temp.path().join(name);
            fs::create_dir(&folder).unwrap();
            folder
        });
        let [archive, other] = ["a.zip", "b.zip"].map(|name| {
            let archive = temp.path().join(name);
            write_zip(&archive, &members());
            archive
        });
        settle();
        list_archive_contents(archive.to_string_lossy().into_owned(), String::new()).unwrap();
        let op = operation(FileOpType::Copy);
        let pause = op.lock().unwrap().pause_flag.clone();
        let (told, opened) = std::sync::mpsc::channel();
        let mut opening = Some((other.join("first.txt"), export.clone(), told));
        let held = pause.clone();
        let hook = move |stage, _: &Path, _: &Path| {
            if let Some((file, export, told)) =
                opening.take_if(|_| stage == Stage::BrokerBeforeSourceRead)
            {
                held.store(true, Ordering::Relaxed);
                std::thread::spawn(move || {
                    native(|| {
                        let open = oxyde_archive::commands::archive::extract_archive_file_to;
                        let _ = told.send(open(&file, &export).map(drop).is_ok());
                    })
                });
            }
            Ok(())
        };
        let (copied, opened) = std::thread::scope(|scope| {
            let resumed = pause.clone();
            let waiting = scope.spawn(move || {
                let opened = opened.recv_timeout(std::time::Duration::from_secs(30));
                resumed.store(false, Ordering::Relaxed);
                opened
            });
            let copied = with_hook_for_tests(hook, || {
                let sources = vec![archive.join("docs/large.txt")];
                FileOperationManager::perform_copy(&op, sources, Some(target.clone()), false, None)
            });
            (copied, waiting.join().unwrap())
        });
        assert_eq!(opened, Ok(true));
        copied.unwrap();
        assert!(target.join("large.txt").exists() && export.join("first.txt").exists());
    });
}

/// Nothing is read again after a cancellation, and nothing is left.
pub fn one_file_decoded_alone_is_cancelled_at_once() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        let archive = temp.path().join("a.zip");
        write_zip(&archive, &members());
        settle();
        list_archive_contents(archive.to_string_lossy().into_owned(), String::new()).unwrap();
        let op = operation(FileOpType::Copy);
        let (stopped, reads) = (op.clone(), Arc::new(AtomicUsize::new(0)));
        let roots = Arc::new(Mutex::new(Vec::new()));
        let (counted, seen) = (reads.clone(), roots.clone());
        let result = with_hook_for_tests(
            move |stage, _, root| {
                if stage == Stage::BrokerBeforeSourceRead {
                    counted.fetch_add(1, Ordering::Relaxed);
                    seen.lock().unwrap().push(root.to_path_buf());
                    cancel(&stopped);
                }
                Ok(())
            },
            || {
                let target = Some(target.clone());
                let sources = vec![archive.join("docs/large.txt")];
                FileOperationManager::perform_copy(&op, sources, target, false, None)
            },
        );
        assert_eq!(result.unwrap_err(), "Operation cancelled");
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        assert!(roots.lock().unwrap().iter().all(|root| !root.exists()));
    });
}

fn cancel(op: &Arc<Mutex<FileOperation>>) {
    op.lock()
        .unwrap()
        .cancel_flag
        .store(true, Ordering::Relaxed);
}

/// A format without dates in its index shows a conflict through a view, of that file alone.
pub fn the_conflict_of_one_file_is_the_one_of_the_whole_archive() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("a.txt"), "here").unwrap();
        let archive = temp.path().join("a.7z");
        write_seven(&archive, &members(), false, true);
        settle();
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let check = || {
            let source = vec![text(&archive.join("docs/a.txt"))];
            let found = oxyde_fs::commands::ops::check_conflicts(source, text(&target));
            let found: Vec<ConflictEntry> = runtime().block_on(found).unwrap();
            assert_eq!(found.len(), 1);
            let shown = |it: &FileEntry| (it.name.clone(), it.path.clone(), it.size, it.is_dir);
            (shown(&found[0].source), shown(&found[0].target))
        };
        let (whole, files) = decoded(check);
        assert!(files > 1, "{files}");
        list_archive_contents(text(&archive), String::new()).unwrap();
        let (alone, one) = decoded(check);
        assert_eq!((alone, one), (whole, 1));
    });
}
