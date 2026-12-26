use super::*;
use crate::models::HistoryManager;
use crate::systems::file_ops::{FileOperationManager, ItemOutcome, OpStatus};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[test]
fn only_what_one_file_explains_lets_the_others_go_on() {
    let after = |error: io::Error, answers| after(&error, || answers);
    // What GVfs answers for a video an iPhone did not convert, then once unplugged.
    let unreadable = || io::Error::from_raw_os_error(5);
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
}

const PHOTOS: [&str; 4] = ["IMG_1.HEIC", "IMG_2.MOV", "IMG_3.HEIC", "IMG_4.MOV"];

impl Phone {
    fn plug(refused: &[&'static str]) -> Self {
        let phone = Self {
            root: tempfile::tempdir().unwrap(),
            target: tempfile::tempdir().unwrap(),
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
        let operation = Arc::new(Mutex::new(FileOperation::new(kind, sources, target, None)));
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(FileOperationManager::execute_operation(
                Arc::new(HistoryManager::new()),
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
    assert_eq!(operation.created_files.len(), 2);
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

/// Nothing goes on for a file of this computer: its disk is failing.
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
    assert!(operation.left_out.is_none());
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
