use super::*;
use crate::models::HistoryManager;
use crate::systems::file_ops::{FileOperationManager, ItemOutcome, OpStatus};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[test]
fn only_what_one_file_explains_lets_the_others_go_on() {
    let after = |error: io::Error, answers| after(&error, || answers);
    // What GVfs answers for a video an iPhone did not convert, then once unplugged: EIO, or
    // ERROR_IO_DEVICE on Windows, where 5 refuses the access.
    let unreadable = || io::Error::from_raw_os_error(if cfg!(windows) { 1117 } else { 5 });
    assert_eq!(after(unreadable(), true), After::Others);
    assert_eq!(after(unreadable(), false), After::Gone);
    for kind in [ErrorKind::NotFound, ErrorKind::TimedOut] {
        assert_eq!(after(kind.into(), true), After::Others, "{kind:?}");
        assert_eq!(after(kind.into(), false), After::Gone, "{kind:?}");
    }
    assert_eq!(after(ErrorKind::NotConnected.into(), true), After::Gone);
    for kind in [
        ErrorKind::Interrupted,
        ErrorKind::PermissionDenied,
        ErrorKind::StorageFull,
        ErrorKind::FileTooLarge,
    ] {
        assert_eq!(after(kind.into(), false), After::Stop, "{kind:?}");
    }
    let differs = io::Error::other(COPY_DIFFERS_FROM_SOURCE);
    assert_eq!(after(differs, true), After::Stop);
}

struct Phone {
    root: tempfile::TempDir,
    target: tempfile::TempDir,
    history: Arc<HistoryManager>,
}

const PHOTOS: [&str; 4] = ["IMG_1.HEIC", "IMG_2.MOV", "IMG_3.HEIC", "IMG_4.MOV"];

impl Phone {
    fn plug(refused: &[&'static str]) -> Self {
        let phone = Self {
            root: tempfile::tempdir().unwrap(),
            target: tempfile::tempdir().unwrap(),
            history: Arc::new(HistoryManager::new()),
        };
        fs::create_dir(phone.root.path().join("202611__")).unwrap();
        for name in PHOTOS {
            fs::write(phone.path(name), name.repeat(1000)).unwrap();
        }
        pretended::plug(phone.root.path(), refused);
        phone
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join("202611__").join(name)
    }

    fn run(&self, kind: FileOpType, sources: Vec<PathBuf>) -> FileOperation {
        let target = Some(self.target.path().to_path_buf());
        self.execute(FileOperation::new(kind, sources, target, None))
    }

    fn execute(&self, operation: FileOperation) -> FileOperation {
        let operation = Arc::new(Mutex::new(operation));
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(FileOperationManager::execute_operation(
                self.history.clone(),
                operation.clone(),
            ));
        let operation = operation.lock().unwrap();
        operation.clone()
    }

    fn received(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.target.path().join(folder))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

fn left(operation: &FileOperation) -> FilesNotGiven {
    match &operation.status {
        OpStatus::Error(message) => FilesNotGiven::from_message(message).expect(message),
        status => panic!("{status:?}"),
    }
}

#[test]
fn a_folder_of_a_phone_is_copied_without_what_it_does_not_give() {
    let phone = Phone::plug(&["IMG_2.MOV", "IMG_4.MOV"]);
    let operation = phone.run(FileOpType::Copy, vec![phone.root.path().join("202611__")]);
    let left = left(&operation);
    assert_eq!((left.failed, left.total), (2, 4));
    let mut names = left.names.clone();
    names.sort();
    let inside = |name| {
        let path = Path::new("202611__").join(name);
        path.to_string_lossy().into_owned()
    };
    assert_eq!(names, [inside("IMG_2.MOV"), inside("IMG_4.MOV")]);
    assert!(left.first.contains("Input/output error"), "{}", left.first);
    // No partial file.
    assert_eq!(phone.received("202611__"), ["IMG_1.HEIC", "IMG_3.HEIC"]);
    assert_eq!(operation.item_states(), [ItemOutcome::Partial]);
    assert_eq!((operation.processed_files, operation.total_files), (2, 4));
    assert_eq!(operation.processed_bytes, 20_000);
    assert_eq!(operation.total_bytes, 20_000);
    let history = phone.history.get_state();
    let created = history.undo_stack[0].details.created_files.as_ref();
    assert_eq!(created.unwrap().len(), 2);
}

#[test]
fn selected_files_a_phone_does_not_give_are_told_apart() {
    let phone = Phone::plug(&["IMG_2.MOV"]);
    let sources = PHOTOS.map(|name| phone.path(name)).to_vec();
    let operation = phone.run(FileOpType::Copy, sources);
    assert_eq!(left(&operation).names, ["IMG_2.MOV"]);
    let done = ItemOutcome::Completed;
    let expected = [done, ItemOutcome::Failed, done, done];
    assert_eq!(operation.item_states(), expected);
}

#[test]
fn a_move_leaves_on_the_phone_what_it_does_not_give() {
    let phone = Phone::plug(&["IMG_3.HEIC"]);
    let folder = phone.root.path().join("202611__");
    // Another volume, as a phone is one.
    let Ok(target) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let phone = Phone { target, ..phone };
    let operation = phone.run(FileOpType::Move, vec![folder.clone()]);
    if operation.status == OpStatus::Completed {
        // Renamed whole: the temporary folder is on this volume too.
        return;
    }
    assert_eq!(left(&operation).names.len(), 1);
    let kept: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].file_name(), "IMG_3.HEIC");
    assert_eq!(
        phone.received("202611__"),
        ["IMG_1.HEIC", "IMG_2.MOV", "IMG_4.MOV"]
    );
    assert_eq!(operation.item_states(), [ItemOutcome::Partial]);
}

#[test]
fn a_file_copied_alone_keeps_its_precise_error() {
    let phone = Phone::plug(&["IMG_2.MOV"]);
    let operation = phone.run(FileOpType::Copy, vec![phone.path("IMG_2.MOV")]);
    let OpStatus::Error(message) = &operation.status else {
        panic!("{:?}", operation.status);
    };
    assert!(message.starts_with("Cannot copy "), "{message}");
    assert_eq!(operation.item_states(), [ItemOutcome::Failed]);
}

/// A file of this computer is asked about, and stops the transfer when nobody answers.
#[test]
fn a_copy_from_a_folder_of_this_computer_still_stops() {
    let phone = Phone::plug(&["IMG_1.HEIC"]);
    let folder = phone.root.path().join("202611__");
    pretended::unplug(phone.root.path());
    let operation = phone.run(FileOpType::Copy, vec![folder]);
    let OpStatus::Error(message) = &operation.status else {
        panic!("{:?}", operation.status);
    };
    assert!(message.starts_with("Cannot copy "), "{message}");
    assert!(operation.left_out.files.is_empty());
    assert!(operation.left_out_retry().is_none());
}

#[test]
fn many_names_are_counted_past_a_limit() {
    let target = Some(PathBuf::from("/target"));
    let source = PathBuf::from("/phone/DCIM");
    let mut operation = FileOperation::new(FileOpType::Copy, vec![source.clone()], target, None);
    operation.total_files = 1000;
    operation.total_bytes = 5000;
    assert_eq!(operation.without_left_out(), Ok(()));
    for number in 0..NAMED + 10 {
        operation.leave_out(
            &source.join(number.to_string()),
            Path::new("DCIM"),
            5,
            format!("cause {number}"),
        );
    }
    let left = FilesNotGiven::from_message(&operation.without_left_out().unwrap_err()).unwrap();
    assert_eq!((left.failed, left.total), (NAMED + 10, 1000));
    assert_eq!(left.names.len(), NAMED);
    assert_eq!(left.first, "cause 0");
    assert_eq!(operation.total_bytes, 5000 - 5 * (NAMED as u64 + 10));
}

/// All of them are there, which a drag out still gives.
#[test]
fn files_of_a_damaged_archive_are_told_even_when_none_is_missing() {
    let manager = FileOperationManager::new();
    let mut operation = FileOperation::new(FileOpType::Extract, Vec::new(), None, None);
    operation.total_files = 1;
    operation.archive_unverified = true;
    let told = operation.without_left_out().unwrap_err();
    let left = FilesNotGiven::from_message(&told).unwrap();
    assert!(left.unverified && !left.skipped);
    assert_eq!((left.failed, left.total), (0, 1));
    operation.status = OpStatus::Error(told);
    let id = operation.id.clone();
    let operation = Arc::new(Mutex::new(operation));
    manager
        .operations
        .lock()
        .unwrap()
        .insert(id.clone(), operation);
    assert!(manager.gave_all_but_links(&id));
}

/// Another volume, as a phone is one. None where the temporary folder is on this one too.
#[cfg(unix)]
fn other_volume(phone: &Phone) -> Option<tempfile::TempDir> {
    use std::os::unix::fs::MetadataExt;
    let target = tempfile::tempdir_in("/dev/shm").ok()?;
    let volume = |path: &Path| fs::metadata(path).unwrap().dev();
    (volume(target.path()) != volume(phone.root.path())).then_some(target)
}

#[test]
fn a_retry_asks_only_for_the_missing_files_and_puts_them_in_their_folder() {
    let phone = Phone::plug(&["IMG_2.MOV", "IMG_9.MOV"]);
    let folder = phone.root.path().join("202611__");
    fs::create_dir(folder.join("Album")).unwrap();
    fs::write(folder.join("Album/IMG_9.MOV"), "nine").unwrap();
    let decided = [folder.clone(), folder.join("IMG_2.MOV")].map(|path| {
        let decision = crate::models::ConflictAction::Replace;
        (path.to_string_lossy().into_owned(), decision)
    });
    let target = phone.target.path().to_path_buf();
    fs::create_dir(target.join("202611__")).unwrap();
    fs::write(target.join("202611__/IMG_2.MOV"), "old").unwrap();
    let first = phone.execute(FileOperation::new(
        FileOpType::Copy,
        vec![folder.clone()],
        Some(target.clone()),
        Some(decided.into()),
    ));
    assert_eq!(left(&first).failed, 2);
    // What was copied, changed since, is not copied again.
    fs::write(target.join("202611__/IMG_1.HEIC"), "edited").unwrap();

    pretended::plug(phone.root.path(), &["IMG_9.MOV"]);
    let retry = phone.execute(first.left_out_retry().unwrap());
    let still = left(&retry);
    assert_eq!((still.failed, still.total), (1, 2));
    let inside = Path::new("202611__").join("Album").join("IMG_9.MOV");
    assert_eq!(still.names, [inside.to_string_lossy()]);
    let read = |name: &str| fs::read_to_string(target.join("202611__").join(name)).unwrap();
    assert_eq!(read("IMG_2.MOV"), "IMG_2.MOV".repeat(1000));
    assert_eq!(read("IMG_1.HEIC"), "edited");

    pretended::plug(phone.root.path(), &[]);
    let last = phone.execute(retry.left_out_retry().unwrap());
    assert_eq!(last.status, OpStatus::Completed);
    assert_eq!(last.sources, [folder.join("Album/IMG_9.MOV")]);
    assert_eq!(read("Album/IMG_9.MOV"), "nine");
    assert!(last.left_out_retry().is_none());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
}

/// GVfs shows the folder of a phone a little longer than the phone is there: the files that
/// fail meanwhile are not ones it refuses.
#[test]
fn a_phone_unplugged_during_a_copy_is_told_and_asked_later_for_the_rest() {
    let phone = Phone::plug(&["IMG_1.HEIC"]);
    pretended::leave_at(phone.root.path(), "IMG_3.HEIC");
    let sources = PHOTOS.map(|name| phone.path(name));
    let first = phone.run(FileOpType::Copy, sources.to_vec());
    let gone = OpStatus::Error(crate::models::error::PORTABLE_DEVICE_GONE.into());
    assert_eq!(first.status, gone);
    assert_eq!(phone.received(""), ["IMG_2.MOV"]);
    // The one it had refused, the one it was giving, then the one it never came to.
    let retry = first.left_out_retry().unwrap();
    let missing = ["IMG_1.HEIC", "IMG_3.HEIC", "IMG_4.MOV"].map(|name| phone.path(name));
    assert_eq!(retry.sources, missing);

    pretended::plug(phone.root.path(), &[]);
    assert_eq!(phone.execute(retry).status, OpStatus::Completed);
    assert_eq!(phone.received(""), PHOTOS);
}

/// The setting of an iPhone changes between the two: its photos have another name.
#[test]
fn a_retry_takes_the_original_of_a_photo_the_device_did_not_convert() {
    let phone = Phone::plug(&["IMG_1.JPG", "IMG_5.JPG", "IMG_6.MOV"]);
    for name in ["IMG_1.JPG", "IMG_5.JPG", "IMG_6.MOV"] {
        fs::write(phone.path(name), name).unwrap();
    }
    for name in ["IMG_1.HEIC", "IMG_3.HEIC"] {
        fs::rename(phone.path(name), phone.path(name).with_extension("tmp")).unwrap();
    }
    let sources = ["IMG_1.JPG", "IMG_5.JPG", "IMG_6.MOV", "IMG_4.MOV"].map(|name| phone.path(name));
    let first = phone.run(FileOpType::Copy, sources.to_vec());
    assert_eq!(left(&first).failed, 3);

    pretended::plug(phone.root.path(), &[]);
    fs::rename(phone.path("IMG_1.JPG"), phone.path("IMG_1.HEIC")).unwrap();
    // The video of its Live Photo, which the first transfer did not ask for.
    fs::write(phone.path("IMG_1.MOV"), "live").unwrap();
    // Deleted meanwhile.
    fs::remove_file(phone.path("IMG_5.JPG")).unwrap();
    let retry = phone.execute(first.left_out_retry().unwrap());
    let still = left(&retry);
    assert_eq!((still.failed, still.total), (1, 3));
    assert_eq!(still.names, ["IMG_5.JPG"]);
    assert!(still.first.starts_with("Cannot find "), "{}", still.first);
    assert!(still.first.ends_with("(os error 2)"), "{}", still.first);
    assert_eq!(phone.received(""), ["IMG_1.HEIC", "IMG_4.MOV", "IMG_6.MOV"]);
    assert!(retry.sources.contains(&phone.path("IMG_1.HEIC")));
    assert!(!retry.sources.contains(&phone.path("IMG_1.JPG")));
    let completed = |outcome: &&ItemOutcome| **outcome == ItemOutcome::Completed;
    assert_eq!(retry.item_states().iter().filter(completed).count(), 2);
    let last = retry.left_out_retry().unwrap();
    assert_eq!(last.sources, [phone.path("IMG_5.JPG")]);
}

#[test]
fn a_retry_waits_for_its_phone() {
    let phone = Phone::plug(&["IMG_2.MOV", "IMG_4.MOV"]);
    let folder = phone.root.path().join("202611__");
    let first = phone.run(FileOpType::Copy, vec![folder.clone()]);
    pretended::plug(phone.root.path(), &[]);
    let away = phone.root.path().with_extension("away");
    fs::rename(phone.root.path(), &away).unwrap();
    let unplugged = phone.execute(first.left_out_retry().unwrap());
    let gone = OpStatus::Error(crate::models::error::PORTABLE_DEVICE_GONE.into());
    assert_eq!(unplugged.status, gone);
    // Mounted before it is unlocked, it shows nothing yet.
    fs::create_dir(phone.root.path()).unwrap();
    let locked = phone.execute(unplugged.left_out_retry().unwrap());
    assert_eq!(locked.status, gone);
    fs::remove_dir(phone.root.path()).unwrap();
    fs::rename(&away, phone.root.path()).unwrap();
    let retry = phone.execute(locked.left_out_retry().unwrap());
    assert_eq!(retry.status, OpStatus::Completed);
    assert_eq!(phone.received("202611__"), PHOTOS);
}

/// A name taken elsewhere in the destination is no conflict, and a file that came meanwhile
/// is kept.
#[test]
fn a_queued_retry_asks_nothing_about_its_destination() {
    let phone = Phone::plug(&["IMG_2.MOV", "IMG_4.MOV"]);
    let folder = phone.root.path().join("202611__");
    let first = phone.run(FileOpType::Copy, vec![folder]);
    pretended::plug(phone.root.path(), &[]);
    let target = phone.target.path();
    fs::write(target.join("IMG_2.MOV"), "elsewhere").unwrap();
    fs::write(target.join("202611__/IMG_4.MOV"), "meanwhile").unwrap();
    let retry = first.left_out_retry().unwrap();
    let reserved = FileOperationManager::reserved_paths(&retry);
    assert!(reserved
        .iter()
        .any(|path| path.ends_with("202611__/img_2.mov")
            && path.contains(&target.file_name().unwrap().to_string_lossy().to_lowercase())));

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let manager = FileOperationManager::new();
    let id = manager.queue_operation_on(runtime.handle(), Arc::new(HistoryManager::new()), retry);
    let started = std::time::Instant::now();
    let status = loop {
        let status = manager.operation_progress(&id).unwrap().status;
        if FileOperationManager::is_final(&status) {
            break status;
        }
        assert!(started.elapsed().as_secs() < 20, "{status:?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(status, OpStatus::Completed);
    let read = |name: &str| fs::read_to_string(target.join(name)).unwrap();
    assert_eq!(read("IMG_2.MOV"), "elsewhere");
    assert_eq!(read("202611__/IMG_4.MOV"), "meanwhile");
    assert_eq!(read("202611__/IMG_2.MOV"), "IMG_2.MOV".repeat(1000));
}

#[cfg(unix)]
#[test]
fn a_retried_move_removes_the_folders_it_empties() {
    let phone = Phone::plug(&["IMG_3.HEIC", "IMG_9.MOV"]);
    let folder = phone.root.path().join("202611__");
    fs::create_dir(folder.join("Album")).unwrap();
    fs::write(folder.join("Album/IMG_9.MOV"), "nine").unwrap();
    let Some(target) = other_volume(&phone) else {
        return;
    };
    let phone = Phone { target, ..phone };
    let first = phone.run(FileOpType::Move, vec![folder.clone()]);
    assert_eq!(left(&first).failed, 2);
    pretended::plug(phone.root.path(), &["IMG_3.HEIC"]);
    let second = phone.execute(first.left_out_retry().unwrap());
    assert_eq!(left(&second).failed, 1);
    assert!(folder.join("IMG_3.HEIC").exists() && !folder.join("Album").exists());
    pretended::plug(phone.root.path(), &[]);
    let last = phone.execute(second.left_out_retry().unwrap());
    assert_eq!(last.status, OpStatus::Completed);
    assert!(!folder.exists() && phone.root.path().exists());
    assert_eq!(
        phone.received("202611__"),
        [
            "Album",
            "IMG_1.HEIC",
            "IMG_2.MOV",
            "IMG_3.HEIC",
            "IMG_4.MOV"
        ]
    );
}

/// The files it did not reach are not among those the device did not give.
#[test]
fn a_transfer_that_stopped_before_its_end_offers_no_retry() {
    let target = Some(PathBuf::from("/target"));
    let source = PathBuf::from("/phone/DCIM");
    let mut operation = FileOperation::new(FileOpType::Copy, vec![source.clone()], target, None);
    operation.total_files = 10;
    operation.leave_out(&source.join("a"), Path::new("DCIM"), 5, "cause".into());
    operation.status = OpStatus::Error("error_disk_full".into());
    assert!(operation.left_out_retry().is_none());
    operation.status = OpStatus::Error(operation.without_left_out().unwrap_err());
    let retry = operation.left_out_retry().unwrap();
    assert_eq!(retry.sources, [source.join("a")]);
    assert_eq!(retry.destination, operation.destination);
}
