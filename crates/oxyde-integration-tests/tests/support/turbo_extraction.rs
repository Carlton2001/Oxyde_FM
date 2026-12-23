//! Extractions with Turbo, whose files overlap: they end as one file after the other does.
use super::{native, operation, test_slots::alone};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use oxyde_platform_api::systems::kept_handles;
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{atomic::Ordering, Arc, Mutex},
    time::Duration,
};

const FILES: usize = 300;
const MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

fn content(index: usize) -> Vec<u8> {
    format!("content of {index} ")
        .repeat(index % 50 * 20 + 1)
        .into_bytes()
}
fn stream(path: &Path) -> String {
    format!("{}:Zone.Identifier", path.display())
}
/// Many small files in a few folders, downloaded from the Internet.
fn archive(folder: &Path) -> PathBuf {
    let path = folder.join("many.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for index in 0..FILES {
        zip.start_file(
            format!("{}/{index}", index % 7),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(&content(index)).unwrap();
    }
    zip.finish().unwrap();
    fs::write(stream(&path), MARK).unwrap();
    path
}
fn extraction(turbo: bool) -> Arc<Mutex<FileOperation>> {
    let op = operation(FileOpType::Extract);
    op.lock()
        .unwrap()
        .turbo_flag
        .store(turbo, Ordering::Relaxed);
    op
}
fn run(op: &Arc<Mutex<FileOperation>>, archive: &Path, target: &Path) -> Result<(), String> {
    FileOperationManager::perform_extract(op, vec![archive.into()], Some(target.into()))
}
fn check(target: &Path) {
    for index in 0..FILES {
        let path = target.join(format!("{}/{index}", index % 7));
        assert_eq!(fs::read(&path).unwrap(), content(index));
        assert_eq!(fs::read(stream(&path)).unwrap(), MARK, "{index}");
    }
}

#[test]
fn turbo_marks_every_file_and_counts_none_before_its_device_has_it() {
    let _slot = alone();
    native(|| {
        for turbo in [true, false] {
            let temp = tempfile::tempdir().unwrap();
            let archive = archive(temp.path());
            let target = temp.path().join("target");
            let op = extraction(turbo);
            let (counted, durable) = (op.clone(), Rc::new(RefCell::new(Vec::new())));
            let seen = durable.clone();
            with_hook_for_tests(
                move |stage, path, _| {
                    if stage == Stage::OutputDurable {
                        let mut seen = seen.borrow_mut();
                        assert!(counted.lock().unwrap().processed_files <= seen.len());
                        seen.push(path.file_name().unwrap().to_str().unwrap().to_owned());
                    }
                    Ok(())
                },
                || run(&op, &archive, &target).unwrap(),
            );
            let expected: Vec<_> = (0..FILES).map(|index| index.to_string()).collect();
            assert_eq!(*durable.borrow(), expected);
            let done = op.lock().unwrap();
            assert_eq!(done.processed_files, FILES);
            assert_eq!(done.total_files, done.processed_files);
            check(&target);
            assert_eq!(kept_handles::open(), 0);
        }
    });
}

#[test]
fn turbo_pauses_then_goes_on_or_stops_and_leaves_nothing() {
    let _slot = alone();
    native(|| {
        for cancelled in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let archive = archive(temp.path());
            let target = temp.path().join("target");
            let op = extraction(true);
            let paused = op.clone();
            let mut files = 0;
            let result = with_hook_for_tests(
                move |stage, _, _| {
                    if stage == Stage::OutputComplete {
                        files += 1;
                        if files == 100 {
                            let locked = paused.lock().unwrap();
                            locked.pause_flag.store(true, Ordering::Release);
                            let (pause, cancel) =
                                (locked.pause_flag.clone(), locked.cancel_flag.clone());
                            let op = paused.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(300));
                                let before = op.lock().unwrap().processed_files;
                                std::thread::sleep(Duration::from_millis(200));
                                // Held: no other file counts meanwhile.
                                let held = op.lock().unwrap().processed_files == before;
                                cancel.store(cancelled || !held, Ordering::Release);
                                pause.store(false, Ordering::Release);
                            });
                        }
                    }
                    Ok(())
                },
                || run(&op, &archive, &target),
            );
            if cancelled {
                assert!(result.is_err());
                assert!(!target.exists());
            } else {
                result.unwrap();
                check(&target);
            }
            assert_eq!(kept_handles::open(), 0);
        }
    });
}

#[test]
fn turbo_reports_the_first_refused_file_and_removes_all() {
    let _slot = alone();
    native(|| {
        for turbo in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let archive = archive(temp.path());
            let target = temp.path().join("target");
            let op = extraction(turbo);
            let result = with_hook_for_tests(
                |stage, path, _| match path.file_name().and_then(|name| name.to_str()) {
                    Some(name @ ("150" | "152")) if stage == Stage::OutputDurable => {
                        Err(std::io::Error::other(format!("refused {name}")))
                    }
                    _ => Ok(()),
                },
                || run(&op, &archive, &target),
            );
            assert_eq!(result.unwrap_err(), "refused 150");
            assert_eq!(op.lock().unwrap().processed_files, 150);
            assert!(!target.exists());
            assert_eq!(kept_handles::open(), 0);
        }
    });
}
