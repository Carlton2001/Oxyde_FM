//! Items that fail on their way from or to a phone, answered about as the interface does.
use super::fake::{Phone, STORAGE};
use super::transfer_tests::tree;
use super::*;
use crate::models::error::FilesNotGiven;
use crate::systems::file_ops::questions::{FailedItem, FailedStep, FailureAnswer};
use crate::systems::file_ops::{FileOpType, ItemOutcome};
use std::collections::HashMap;
use std::fs;
use std::time::Duration;

struct Asked {
    result: Result<(), String>,
    op: Arc<Mutex<FileOperation>>,
    items: Vec<FailedItem>,
}

impl Asked {
    fn done(&self) {
        self.result.clone().unwrap();
        let op = self.op.lock().unwrap();
        assert_eq!(op.processed_files, op.total_files);
        assert_eq!(op.processed_bytes, op.total_bytes);
        assert_eq!(op.copy_stages.verified(), op.verification_total);
    }

    fn left(&self) -> Vec<String> {
        let message = self.result.clone().unwrap_err();
        let left = FilesNotGiven::from_message(&message).expect(&message);
        let names = left.names.iter().map(|name| name.replace('\\', "/"));
        names.collect()
    }

    fn steps(&self) -> Vec<(FailedStep, String)> {
        let name = |item: &FailedItem| {
            let source = item.source.to_string_lossy().replace('\\', "/");
            source.rsplit('/').next().unwrap().to_owned()
        };
        let steps = self.items.iter().map(|item| (item.step, name(item)));
        steps.collect()
    }

    fn outcomes(&self) -> Vec<ItemOutcome> {
        let mut op = self.op.lock().unwrap();
        op.execution_started = true;
        op.status = match &self.result {
            Ok(()) => OpStatus::Completed,
            Err(error) => OpStatus::Error(error.clone()),
        };
        op.item_states()
    }
}

/// Transfers `sources` on this thread, the phone's, while another one answers.
fn run(
    kind: FileOpType,
    sources: &[&str],
    target: &str,
    answer: impl FnMut(&FailedItem) -> Option<FailureAnswer> + Send,
) -> Asked {
    let sources = sources.iter().map(PathBuf::from).collect();
    transfer(
        FileOperation::new(kind, sources, Some(target.into()), None),
        answer,
    )
}

fn transfer(
    op: FileOperation,
    mut answer: impl FnMut(&FailedItem) -> Option<FailureAnswer> + Send,
) -> Asked {
    let (sources, target) = (op.sources.clone(), op.destination.clone());
    let is_move = op.op_type == FileOpType::Move;
    let resolutions = op.resolutions.clone();
    let op = Arc::new(Mutex::new(op.asking_about_failures()));
    let (questions, cancel) = {
        let op = op.lock().unwrap();
        (op.questions.clone(), op.cancel_flag.clone())
    };
    let ended = AtomicBool::new(false);
    let (result, items) = std::thread::scope(|scope| {
        let answering = scope.spawn(|| {
            let mut items: Vec<FailedItem> = Vec::new();
            while !ended.load(Ordering::Relaxed) {
                let known = items.last().map_or(0, |item| item.question);
                if let Some(item) = questions.shown().filter(|item| item.question != known) {
                    match answer(&item) {
                        Some(answer) => assert!(questions.answer(item.question, answer)),
                        None => cancel.store(true, Ordering::Relaxed),
                    }
                    items.push(item);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            items
        });
        let result = FileOperationManager::perform_copy(&op, sources, target, is_move, resolutions);
        ended.store(true, Ordering::Relaxed);
        (result, answering.join().unwrap())
    });
    Asked { result, op, items }
}

/// The Retry of the final notice.
fn retried(first: &Asked) -> Asked {
    first.outcomes();
    let retry = first.op.lock().unwrap().left_out_retry().unwrap();
    transfer(retry, |_| None)
}

const NAMES: [&str; 2] = ["un.txt", "deux.txt"];

/// Fails a file of `album` on its way to `target`, then gives it at the end. `replaced` also has
/// one of each name there, and the user's agreement to replace those.
fn left_then_given(
    phone: &Phone,
    kind: FileOpType,
    album: &str,
    target: &str,
    replaced: bool,
) -> Asked {
    let within = target
        .strip_prefix(STORAGE)
        .unwrap()
        .trim_start_matches('/');
    let at = |name: &str| match within {
        "" => name.to_owned(),
        _ => format!("{within}/{name}"),
    };
    let mut resolutions = HashMap::new();
    for name in NAMES {
        // Of another folder: nobody was asked about these.
        phone.file(&at(name), b"autre");
        if replaced {
            let path = if is_portable(Path::new(album)) {
                portable_path::child(album, name)
            } else {
                Path::new(album).join(name).to_str().unwrap().to_owned()
            };
            resolutions.insert(path, crate::models::ConflictAction::Replace);
        }
    }
    if replaced {
        phone.folder(&at("Album"));
        for name in NAMES {
            phone.file(&at(&format!("Album/{name}")), b"ancien");
        }
    }
    let sources = vec![PathBuf::from(album)];
    let op = FileOperation::new(kind, sources, Some(target.into()), Some(resolutions));
    phone.failing(&["write"]);
    let first = transfer(op, |_| Some(FailureAnswer::Skip));
    assert_eq!(first.items.len(), 1);
    let left = first.steps().remove(0).1;
    assert_eq!(first.left(), [format!("Album/{left}")]);
    if !replaced {
        // The user may remove it meanwhile, and what it received.
        for name in NAMES {
            phone.without(&at(&format!("Album/{name}")));
        }
        phone.without(&at("Album"));
    }
    phone.with_moves();
    let again = retried(&first);
    again.done();
    assert!(again.items.is_empty());
    let given = at(&format!("Album/{left}"));
    assert_eq!(phone.content(&given).unwrap(), left.as_bytes());
    for name in NAMES {
        assert_eq!(phone.content(&at(name)).unwrap(), b"autre");
    }
    again
}

#[test]
fn a_file_sent_at_last_goes_in_its_folder() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for replaced in [false, true] {
            let phone = Phone::plug();
            let disk = tempfile::tempdir().unwrap();
            let album = disk.path().join("Album");
            fs::create_dir(&album).unwrap();
            for name in NAMES {
                fs::write(album.join(name), name).unwrap();
            }
            let is_move = kind == FileOpType::Move;
            let path = album.to_str().unwrap();
            left_then_given(&phone, kind.clone(), path, STORAGE, replaced);
            assert_eq!(album.exists(), !is_move);
        }
    }
}

#[test]
fn a_file_of_the_phone_copied_or_moved_on_it_at_last_goes_in_its_folder() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for replaced in [false, true] {
            let phone = Phone::plug();
            phone.without_moves();
            let target = phone.folder("Cible");
            phone.folder("Source");
            let album = phone.folder("Source/Album");
            for name in NAMES {
                phone.file(&format!("Source/Album/{name}"), name.as_bytes());
            }
            let is_move = kind == FileOpType::Move;
            left_then_given(&phone, kind.clone(), &album, &target, replaced);
            let source = phone.tree().contains(&"Source/Album/".to_owned());
            assert_eq!(source, !is_move);
        }
    }
}

/// Its folder still holds something: only what the move emptied goes.
#[test]
fn a_file_moved_at_last_on_the_phone_leaves_the_rest_of_its_folder() {
    let phone = Phone::plug();
    phone.without_moves();
    let target = phone.folder("Cible");
    let album = phone.folder("Album");
    for name in NAMES {
        phone.file(&format!("Album/{name}"), name.as_bytes());
    }
    phone.failing(&["write"]);
    let first = run(FileOpType::Move, &[&album], &target, |_| {
        Some(FailureAnswer::Skip)
    });
    phone.file("Album/nouveau.txt", b"nouveau");
    phone.with_moves();
    retried(&first).done();
    let whole = [
        "Album/",
        "Album/nouveau.txt",
        "Cible/",
        "Cible/Album/",
        "Cible/Album/deux.txt",
        "Cible/Album/un.txt",
    ];
    assert_eq!(phone.tree(), whole);
}

#[cfg(unix)]
#[test]
fn a_file_sent_whose_copy_left_goes_back_in_its_folder() {
    use std::os::unix::fs::PermissionsExt;
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let album = disk.path().join("Album");
    fs::create_dir(&album).unwrap();
    for name in NAMES {
        fs::write(album.join(name), name).unwrap();
    }
    let mode = |mode| fs::set_permissions(&album, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    let first = run(
        FileOpType::Move,
        &[album.to_str().unwrap()],
        STORAGE,
        |item| {
            let name = item.source.file_name().unwrap().to_str().unwrap();
            phone.without(&format!("Album/{name}"));
            Some(FailureAnswer::Retry)
        },
    );
    mode(0o755);
    assert_eq!(first.items.len(), 2);
    assert_eq!(first.left().len(), 2);
    retried(&first).done();
    assert_eq!(phone.tree(), ["Album/", "Album/deux.txt", "Album/un.txt"]);
    assert!(!album.exists());
}

fn named(item: &FailedItem, name: &str) -> bool {
    item.source.to_string_lossy().ends_with(name)
}

#[test]
fn a_file_the_phone_does_not_take_is_tried_again_or_left() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for answer in [FailureAnswer::Retry, FailureAnswer::Skip] {
            let phone = Phone::plug();
            let disk = tempfile::tempdir().unwrap();
            let album = disk.path().join("Album");
            fs::create_dir(&album).unwrap();
            fs::write(album.join("un.txt"), b"un").unwrap();
            fs::write(album.join("deux.txt"), b"deux").unwrap();
            phone.corrupting();
            let asked = run(kind.clone(), &[album.to_str().unwrap()], STORAGE, |_| {
                Some(answer)
            });
            assert_eq!(asked.items.len(), 1);
            let (step, name) = asked.steps().remove(0);
            let is_move = kind == FileOpType::Move;
            let expected = if is_move {
                FailedStep::Move
            } else {
                FailedStep::Copy
            };
            assert_eq!(step, expected);
            assert!(asked.items[0].retry && asked.items[0].others);
            let other = if name == "un.txt" {
                "deux.txt"
            } else {
                "un.txt"
            };
            if answer == FailureAnswer::Retry {
                asked.done();
                let whole = ["Album/", "Album/deux.txt", "Album/un.txt"];
                assert_eq!(phone.tree(), whole);
                assert_eq!(album.exists(), !is_move);
            } else {
                assert_eq!(asked.left().len(), 1);
                assert_eq!(
                    phone.tree(),
                    ["Album/".to_owned(), format!("Album/{other}")]
                );
                assert!(album.join(&name).exists());
                assert_eq!(album.join(other).exists(), !is_move);
                assert_eq!(asked.outcomes(), [ItemOutcome::Partial]);
            }
        }
    }
}

#[test]
fn a_folder_the_phone_does_not_create_is_left_with_what_it_holds() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        let (left, sent) = (disk.path().join("gauche"), disk.path().join("envoi.txt"));
        fs::create_dir_all(left.join("vide")).unwrap();
        fs::write(left.join("dedans.txt"), b"dedans").unwrap();
        fs::write(&sent, b"envoi").unwrap();
        phone.failing(&["create folder"]);
        let sources = [left.to_str().unwrap(), sent.to_str().unwrap()];
        let asked = run(kind.clone(), &sources, STORAGE, |_| {
            Some(FailureAnswer::Skip)
        });
        assert_eq!(asked.items.len(), 1);
        assert_eq!(asked.left(), ["gauche"]);
        assert_eq!(phone.tree(), ["envoi.txt"]);
        // Even the empty folder.
        assert_eq!(tree(&left), ["dedans.txt", "vide/"]);
        assert_eq!(sent.exists(), kind == FileOpType::Copy);
        let outcomes = [ItemOutcome::Failed, ItemOutcome::Completed];
        assert_eq!(asked.outcomes(), outcomes);
    }
}

#[test]
fn a_moved_file_the_phone_keeps_is_removed_when_tried_again() {
    for answer in [FailureAnswer::Retry, FailureAnswer::Skip] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        let first = phone.file("premier.txt", b"premier");
        let second = phone.file("second.txt", b"second");
        phone.failing(&["remove"]);
        let target = disk.path().to_str().unwrap();
        let asked = run(FileOpType::Move, &[&first, &second], target, |_| {
            Some(answer)
        });
        let expected = [(FailedStep::Removal, "premier.txt".to_owned())];
        assert_eq!(asked.steps(), expected);
        assert_eq!(tree(disk.path()), ["premier.txt", "second.txt"]);
        if answer == FailureAnswer::Retry {
            asked.done();
            assert!(phone.tree().is_empty());
            // Received once.
            let reads = phone
                .requests()
                .iter()
                .filter(|name| **name == "read")
                .count();
            assert_eq!(reads, 2 + 3);
        } else {
            assert_eq!(asked.left(), ["premier.txt"]);
            assert_eq!(phone.tree(), ["premier.txt"]);
            // Copied: nothing is to try again.
            assert!(asked.op.lock().unwrap().left_out_retry().is_none());
        }
    }
}

/// The phone gives both files: nothing is to be blamed on it.
#[test]
fn a_file_the_destination_refuses_is_asked_about() {
    use crate::systems::file_ops::space::pretended;
    // A defect of the disk, then its departure.
    let (defect, gone) = if cfg!(windows) { (1117, 1167) } else { (5, 19) };
    for (code, kind) in [
        (defect, FileOpType::Copy),
        (defect, FileOpType::Move),
        (gone, FileOpType::Copy),
    ] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        pretended::refuse(disk.path(), 10, Some(code));
        let first = phone.file("premier.txt", b"bien trop long");
        let second = phone.file("second.txt", b"second");
        let target = disk.path().to_str().unwrap();
        let asked = run(kind.clone(), &[&first, &second], target, skip);
        if code == gone {
            // It stops there, without a question.
            assert!(asked.items.is_empty());
            let message = asked.result.unwrap_err();
            assert!(FilesNotGiven::from_message(&message).is_none(), "{message}");
            assert!(tree(disk.path()).is_empty());
            continue;
        }
        let step = match kind {
            FileOpType::Move => FailedStep::Move,
            _ => FailedStep::Copy,
        };
        assert_eq!(asked.steps(), [(step, "premier.txt".to_owned())]);
        assert_eq!(asked.left(), ["premier.txt"]);
        assert_eq!(tree(disk.path()), ["second.txt"]);
        assert!(phone.content("premier.txt").is_some());
    }
}

/// The only copy left is the phone's.
#[test]
fn a_moved_file_stays_on_the_phone_when_its_copy_left_during_the_question() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let source = phone.file("photo.jpg", b"photo");
    let other = phone.file("autre.jpg", b"autre");
    phone.failing(&["remove"]);
    let copy = disk.path().join("photo.jpg");
    let target = disk.path().to_str().unwrap();
    let asked = run(FileOpType::Move, &[&source, &other], target, |_| {
        fs::remove_file(&copy).unwrap();
        Some(FailureAnswer::Retry)
    });
    assert_eq!(asked.left(), ["photo.jpg"]);
    assert_eq!(phone.content("photo.jpg").unwrap(), b"photo");
    assert_eq!(phone.tree(), ["photo.jpg"]);
    let op = asked.op.lock().unwrap();
    assert!(op.created_files.iter().all(|path| *path != copy));
}

#[test]
fn a_file_sent_stays_when_the_phone_lost_it_during_the_question() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let (first, second) = (disk.path().join("a.txt"), disk.path().join("b.txt"));
    fs::write(&first, b"premier").unwrap();
    fs::write(&second, b"second").unwrap();
    let sources = [first.to_str().unwrap(), second.to_str().unwrap()];

    phone.failing(&["write"]);
    let asked = run(FileOpType::Move, &sources, STORAGE, |item| {
        assert!(named(item, "a.txt"));
        // Another program sent one of that name meanwhile.
        phone.file("a.txt", b"autre");
        phone.giving_all();
        Some(if item.question > 1 {
            FailureAnswer::Skip
        } else {
            FailureAnswer::Retry
        })
    });
    assert_eq!(asked.items.len(), 2);
    assert_eq!(asked.left(), ["a.txt"]);
    assert_eq!(fs::read(&first).unwrap(), b"premier");
    assert!(!second.exists());
}

#[test]
fn a_move_on_the_phone_that_fails_is_tried_again_or_left() {
    for answer in [FailureAnswer::Retry, FailureAnswer::Skip] {
        let phone = Phone::plug();
        let target = phone.folder("Cible");
        let first = phone.file("premier.txt", b"premier");
        let second = phone.file("second.txt", b"second");
        phone.failing(&["relocate"]);
        let asked = run(FileOpType::Move, &[&first, &second], &target, |_| {
            Some(answer)
        });
        let expected = [(FailedStep::Move, "premier.txt".to_owned())];
        assert_eq!(asked.steps(), expected);
        if answer == FailureAnswer::Retry {
            asked.done();
            let whole = ["Cible/", "Cible/premier.txt", "Cible/second.txt"];
            assert_eq!(phone.tree(), whole);
        } else {
            assert_eq!(asked.left(), ["premier.txt"]);
            assert_eq!(phone.tree(), ["Cible/", "Cible/second.txt", "premier.txt"]);
        }
    }
}

#[test]
fn a_file_of_the_phone_copied_on_it_is_removed_only_once() {
    let phone = Phone::plug();
    let target = phone.folder("Cible");
    phone.without_moves();
    let first = phone.file("premier.txt", b"premier");
    let second = phone.file("second.txt", b"second");
    phone.failing(&["remove"]);
    let asked = run(FileOpType::Move, &[&first, &second], &target, |_| {
        Some(FailureAnswer::Retry)
    });
    asked.done();
    assert_eq!(asked.steps(), [(FailedStep::Removal, "premier.txt".into())]);
    let whole = ["Cible/", "Cible/premier.txt", "Cible/second.txt"];
    assert_eq!(phone.tree(), whole);
}

#[test]
fn a_phone_that_left_is_not_asked_about_and_a_cancelled_question_ends_the_copy() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let source = disk.path().join("a.txt");
    fs::write(&source, b"premier").unwrap();
    let source = source.to_str().unwrap();
    phone.unplugged_after(4);
    let asked = run(FileOpType::Copy, &[source], STORAGE, |_| {
        Some(FailureAnswer::Retry)
    });
    assert!(asked.items.is_empty());
    assert_eq!(asked.result.unwrap_err(), PORTABLE_DEVICE_GONE);

    let phone = Phone::plug();
    phone.failing(&["write"]);
    let asked = run(FileOpType::Copy, &[source], STORAGE, |_| None);
    assert_eq!(asked.items.len(), 1);
    assert!(asked.result.is_err());
    assert!(phone.tree().is_empty());
}

/// Two folders `dir`, one in `x` and one in `y`, which go to one folder of the phone.
struct Twins {
    phone: Phone,
    disk: tempfile::TempDir,
    sources: [String; 2],
    target: String,
    /// Whether they are on the phone.
    inside: bool,
}

const TWINS: [(&str, &str); 2] = [("x", "dir/un"), ("y", "dir/deux")];

impl Twins {
    fn new(inside: bool) -> Self {
        let (phone, disk) = (Phone::plug(), tempfile::tempdir().unwrap());
        phone.without_moves();
        let target = phone.folder("cible");
        let sources = TWINS.map(|(root, name)| {
            if inside {
                phone.folder(root);
                let source = phone.folder(&format!("{root}/dir"));
                phone.folder(&format!("{root}/dir/vide"));
                phone.file(&format!("{root}/{name}"), name.as_bytes());
                return source;
            }
            let root = disk.path().join(root);
            fs::create_dir_all(root.join("dir/vide")).unwrap();
            fs::write(root.join(name), name).unwrap();
            root.join("dir").to_str().unwrap().to_owned()
        });
        Self {
            phone,
            disk,
            sources,
            target,
            inside,
        }
    }

    fn within(&self, folder: &str) -> Vec<String> {
        let folder = format!("{folder}/");
        let tree = self.phone.tree().into_iter();
        let below = tree.filter_map(|path| path.strip_prefix(&folder).map(str::to_owned));
        below.filter(|path| !path.is_empty()).collect()
    }

    fn given(&self) -> Vec<String> {
        self.within("cible")
    }

    /// What is left in `x` and in `y`.
    fn left(&self) -> [Vec<String>; 2] {
        ["x", "y"].map(|root| match self.inside {
            true => self.within(root),
            false => tree(&self.disk.path().join(root)),
        })
    }

    /// Sends both, each item that fails being skipped.
    fn sent(&self, kind: FileOpType) -> Asked {
        let sources = self.sources.each_ref().map(String::as_str);
        run(kind, &sources, &self.target, skip)
    }
}

fn skip(_: &FailedItem) -> Option<FailureAnswer> {
    Some(FailureAnswer::Skip)
}

fn ways() -> [(bool, FileOpType); 4] {
    let [copy, moved] = [FileOpType::Copy, FileOpType::Move];
    [
        (false, copy.clone()),
        (false, moved.clone()),
        (true, copy),
        (true, moved),
    ]
}

#[test]
fn a_folder_left_out_does_not_take_another_of_its_name_with_it() {
    for (inside, kind) in ways() {
        let twins = Twins::new(inside);
        twins.phone.failing(&["create folder"]);
        let asked = twins.sent(kind.clone());
        assert_eq!(asked.items.len(), 1, "{inside} {kind:?}");
        assert_eq!(asked.left(), ["dir"], "{inside} {kind:?}");
        assert_eq!(twins.given(), ["dir/", "dir/deux", "dir/vide/"]);
        let [first, second] = twins.left();
        assert_eq!(first, ["dir/", "dir/un", "dir/vide/"], "{inside} {kind:?}");
        assert_eq!(second.is_empty(), kind == FileOpType::Move, "{inside}");
        let outcomes = [ItemOutcome::Failed, ItemOutcome::Completed];
        assert_eq!(asked.outcomes(), outcomes, "{inside} {kind:?}");
        retried(&asked).done();
        let given = ["dir/", "dir/deux", "dir/un", "dir/vide/"];
        assert_eq!(twins.given(), given, "{inside} {kind:?}");
    }
}

#[test]
fn folders_of_one_name_left_out_are_all_told_and_tried_again() {
    for (inside, kind) in ways() {
        let twins = Twins::new(inside);
        let whole = twins.left();
        twins.phone.failing(&["create folder"; 2]);
        let mut asked = twins.sent(kind.clone());
        for refused in [true, false] {
            let case = format!("{inside} {kind:?} {refused}");
            assert_eq!(asked.items.len(), 2, "{case}");
            assert_eq!(asked.left(), ["dir", "dir"], "{case}");
            let message = asked.result.clone().unwrap_err();
            let left = FilesNotGiven::from_message(&message).unwrap();
            assert_eq!((left.failed, left.total), (2, 2), "{case}");
            assert_eq!(twins.left(), whole, "{case}");
            asked.outcomes();
            let retry = asked.op.lock().unwrap().left_out_retry().unwrap();
            assert_eq!(retry.sources.len(), 2, "{case}");
            if refused {
                twins.phone.failing(&["create folder"; 2]);
            }
            asked = transfer(retry, skip);
        }
        asked.done();
        let given = ["dir/", "dir/deux", "dir/un", "dir/vide/"];
        assert_eq!(twins.given(), given, "{inside} {kind:?}");
        let gone = kind == FileOpType::Move;
        assert!(twins.left().iter().all(|left| left.is_empty() == gone));
    }
}

/// The folders of the files a retry sends are made again, and refused again.
#[test]
fn files_of_folders_of_one_name_refused_again_are_all_kept() {
    for (inside, kind) in ways() {
        let twins = Twins::new(inside);
        twins.phone.failing(&["write"; 2]);
        let first = twins.sent(kind.clone());
        assert_eq!(first.left(), ["dir/un", "dir/deux"], "{inside} {kind:?}");
        for name in ["dir", "dir/vide"] {
            twins.phone.without(&format!("cible/{name}"));
        }
        twins.phone.failing(&["create folder"; 2]);
        first.outcomes();
        let retry = first.op.lock().unwrap().left_out_retry().unwrap();
        let second = transfer(retry, skip);
        assert_eq!(second.left(), ["dir", "dir"], "{inside} {kind:?}");
        assert!(twins.given().is_empty(), "{inside} {kind:?}");
        retried(&second).done();
        let given = ["dir/", "dir/deux", "dir/un"];
        assert_eq!(twins.given(), given, "{inside} {kind:?}");
        for (left, (_, name)) in twins.left().iter().zip(TWINS) {
            let stays = left.iter().any(|left| left == name);
            assert_eq!(stays, kind == FileOpType::Copy, "{inside} {name}");
        }
    }
}

/// The folder that is to hold both takes nothing at first.
#[cfg(unix)]
#[test]
fn folders_of_the_phone_of_one_name_left_out_are_all_told_and_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let (phone, disk) = (Phone::plug(), tempfile::tempdir().unwrap());
        let album = disk.path().join("Album");
        fs::create_dir(&album).unwrap();
        let mode = |mode| fs::set_permissions(&album, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o555);
        let sources = TWINS.map(|(root, name)| {
            phone.folder(root);
            let source = phone.folder(&format!("{root}/Album"));
            phone.folder(&format!("{root}/Album/dir"));
            phone.folder(&format!("{root}/Album/dir/vide"));
            phone.file(&format!("{root}/Album/{name}"), name.as_bytes());
            source
        });
        let whole = phone.tree();
        let sources = sources.each_ref().map(String::as_str);
        let target = disk.path().to_str().unwrap();
        let mut asked = run(kind.clone(), &sources, target, skip);
        for refused in [true, false] {
            assert_eq!(asked.items.len(), 2, "{kind:?} {refused}");
            assert_eq!(asked.left(), ["Album/dir", "Album/dir"], "{kind:?}");
            assert_eq!(phone.tree(), whole, "{kind:?} {refused}");
            asked.outcomes();
            let retry = asked.op.lock().unwrap().left_out_retry().unwrap();
            assert_eq!(retry.sources.len(), 2, "{kind:?} {refused}");
            if !refused {
                mode(0o755);
            }
            asked = transfer(retry, skip);
        }
        asked.done();
        let given = ["dir/", "dir/deux", "dir/un", "dir/vide/"];
        assert_eq!(tree(&album), given, "{kind:?}");
        let left = phone.tree();
        assert_eq!(
            left.iter().any(|path| path.contains("dir")),
            kind == FileOpType::Copy
        );
    }
}

/// What it holds is named once, and tried again with it.
#[cfg(unix)]
#[test]
fn a_folder_left_out_counts_for_the_one_that_could_not_be_read_there() {
    use std::os::unix::fs::PermissionsExt;
    let (phone, disk) = (Phone::plug(), tempfile::tempdir().unwrap());
    let album = disk.path().join("Album");
    let closed = album.join("closed");
    fs::create_dir_all(&closed).unwrap();
    fs::write(closed.join("un.txt"), "un").unwrap();
    let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    mode(0);
    phone.failing(&["create folder"]);
    let first = run(FileOpType::Copy, &[album.to_str().unwrap()], STORAGE, skip);
    mode(0o755);
    assert_eq!((first.items.len(), first.left()), (2, vec!["Album".into()]));
    retried(&first).done();
    let whole = ["Album/", "Album/closed/", "Album/closed/un.txt"];
    assert_eq!(phone.tree(), whole);
}
