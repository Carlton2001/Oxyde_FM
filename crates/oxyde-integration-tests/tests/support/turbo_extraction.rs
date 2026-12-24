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

const LARGE: usize = 24;

fn large_content(index: usize) -> Vec<u8> {
    (0..1_500_000 + index)
        .map(|i| ((i * (index + 3)) ^ (i / 251)) as u8)
        .collect()
}
/// Members large enough for the worker to decode them side by side.
fn large_archive(folder: &Path) -> PathBuf {
    let path = folder.join("large.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for index in 0..LARGE {
        zip.start_file(index.to_string(), zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&large_content(index)).unwrap();
    }
    zip.finish().unwrap();
    path
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Midway {
    Nothing,
    TurboOff,
    TurboOn,
    Pause,
    Cancel,
}

#[test]
fn members_decoded_side_by_side_follow_every_control_midway() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = large_archive(temp.path());
        for midway in [
            Midway::Nothing,
            Midway::TurboOff,
            Midway::TurboOn,
            Midway::Pause,
            Midway::Cancel,
        ] {
            let target = temp.path().join(format!("{midway:?}"));
            let op = extraction(midway != Midway::TurboOn);
            let control = op.clone();
            let mut files = 0;
            let result = with_hook_for_tests(
                move |stage, _, _| {
                    files += usize::from(stage == Stage::OutputComplete);
                    if stage != Stage::OutputComplete || files != LARGE / 3 {
                        return Ok(());
                    }
                    let locked = control.lock().unwrap();
                    match midway {
                        Midway::Nothing => {}
                        Midway::TurboOff => locked.turbo_flag.store(false, Ordering::Release),
                        Midway::TurboOn => locked.turbo_flag.store(true, Ordering::Release),
                        Midway::Cancel => locked.cancel_flag.store(true, Ordering::Release),
                        Midway::Pause => {
                            let pause = locked.pause_flag.clone();
                            pause.store(true, Ordering::Release);
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(400));
                                pause.store(false, Ordering::Release);
                            });
                        }
                    }
                    Ok(())
                },
                || run(&op, &archive, &target),
            );
            if midway == Midway::Cancel {
                assert!(result.is_err());
                assert!(!target.exists());
            } else {
                result.unwrap();
                for index in 0..LARGE {
                    let extracted = fs::read(target.join(index.to_string())).unwrap();
                    assert!(extracted == large_content(index), "{midway:?} {index}");
                }
            }
            assert_eq!(kept_handles::open(), 0);
        }
    });
}

#[test]
fn a_damaged_member_decoded_ahead_leaves_nothing() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = large_archive(temp.path());
        let mut bytes = fs::read(&archive).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x55;
        fs::write(&archive, bytes).unwrap();
        let mut errors = Vec::new();
        for turbo in [false, true] {
            let target = temp.path().join("target");
            errors.push(run(&extraction(turbo), &archive, &target).unwrap_err());
            assert!(!target.exists());
            assert_eq!(kept_handles::open(), 0);
        }
        assert_eq!(errors[0], errors[1]);
    });
}

#[test]
fn protected_members_decoded_side_by_side_ask_for_their_password() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    use oxyde_core::models::error::ArchivePasswordFailure;
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("locked.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .with_aes_encryption(zip::AesMode::Aes256, "correct horse");
        for index in 0..LARGE {
            zip.start_file(index.to_string(), options).unwrap();
            zip.write_all(&large_content(index)).unwrap();
        }
        zip.finish().unwrap();
        let target = temp.path().join("target");
        for (password, refusal) in [
            (None, Some(ArchivePasswordFailure::Required)),
            (Some("wrong"), Some(ArchivePasswordFailure::Wrong)),
            (Some("correct horse"), None),
        ] {
            if let Some(password) = password {
                remember(&archive, ArchiveSecret::new(password.into()).unwrap());
            }
            let result = run(&extraction(true), &archive, &target);
            assert_eq!(
                result
                    .err()
                    .map(|error| ArchivePasswordFailure::from_message(&error).unwrap()),
                refusal
            );
            assert_eq!(target.exists(), refusal.is_none());
        }
        forget(&archive);
        for index in 0..LARGE {
            let extracted = fs::read(target.join(index.to_string())).unwrap();
            assert!(extracted == large_content(index), "{index}");
        }
    });
}
