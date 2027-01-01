use super::fake::{Phone, STORAGE};
use super::*;
use crate::models::error::{FilesNotGiven, NotEnoughSpace, MOVED_COPY_GONE, OVERLAPPING_SOURCES};
use crate::models::{ConflictEntry, HistoryManager};
use crate::systems::file_ops::{space::pretended, FileOpType, ItemOutcome};
use std::fs;

pub(super) struct Outcome {
    pub(super) result: Result<(), String>,
    op: Arc<Mutex<FileOperation>>,
}

impl Outcome {
    pub(super) fn done(self) -> Arc<Mutex<FileOperation>> {
        self.result.unwrap();
        let op = self.op.lock().unwrap();
        assert_eq!(op.processed_files, op.total_files);
        assert_eq!(op.processed_bytes, op.total_bytes);
        assert_eq!(op.copy_stages.verified(), op.verification_total);
        assert_eq!(op.copy_stages.stage(), None);
        drop(op);
        self.op
    }

    /// The outcome of each source once the operation ended as it did.
    pub(super) fn items(&self) -> Vec<ItemOutcome> {
        let mut op = self.op.lock().unwrap();
        op.execution_started = true;
        op.status = match &self.result {
            Ok(()) => OpStatus::Completed,
            Err(error) => OpStatus::Error(error.clone()),
        };
        op.item_states()
    }
}

fn run(kind: FileOpType, sources: &[&str], target: &str, replaced: &[&str]) -> Outcome {
    prepared(kind, sources, target, replaced, |_| {})
}

fn prepared(
    kind: FileOpType,
    sources: &[&str],
    target: &str,
    replaced: &[&str],
    prepare: impl FnOnce(&FileOperation),
) -> Outcome {
    let replaced = replaced.iter().map(|path| (*path, ConflictAction::Replace));
    decided(kind, sources, target, replaced, prepare)
}

pub(super) fn decided<'a>(
    kind: FileOpType,
    sources: &[&str],
    target: &str,
    decisions: impl Iterator<Item = (&'a str, ConflictAction)>,
    prepare: impl FnOnce(&FileOperation),
) -> Outcome {
    let resolutions = decisions.map(|(path, action)| (path.to_owned(), action));
    let resolutions = resolutions.collect();
    let sources: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
    let op = Arc::new(Mutex::new(FileOperation::new(
        kind.clone(),
        sources.clone(),
        Some(target.into()),
        None,
    )));
    prepare(&op.lock().unwrap());
    let result = FileOperationManager::perform_copy(
        &op,
        sources,
        Some(target.into()),
        kind == FileOpType::Move,
        Some(resolutions),
    );
    Outcome { result, op }
}

fn copy(sources: &[&str], target: &str) -> Outcome {
    run(FileOpType::Copy, sources, target, &[])
}
fn moved(sources: &[&str], target: &str) -> Outcome {
    run(FileOpType::Move, sources, target, &[])
}

/// What a folder of the computer holds, sorted; folders end with `/`.
pub(super) fn tree(root: &Path) -> Vec<String> {
    let mut tree: Vec<String> = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let path = entry.path().strip_prefix(root).unwrap();
            let end = if entry.file_type().is_dir() { "/" } else { "" };
            format!("{}{end}", path.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    tree.sort();
    tree
}

fn long() -> Vec<u8> {
    (0..25_500).map(|index| (index % 251) as u8).collect()
}

#[test]
fn a_folder_of_a_phone_is_copied_with_its_dates_and_can_be_undone() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let album = phone.folder("Album");
    phone.folder("Album/vide");
    phone.file("Album/long.bin", &long());
    phone.file("Album/a:b?.txt", b"nom");
    phone.file("Album/rien", b"");
    let before = phone.tree();
    let target = disk.path().to_str().unwrap();
    let op = copy(&[&album], target).done();
    let name = if cfg!(windows) {
        "a_b_.txt"
    } else {
        "a:b?.txt"
    };
    let names = ["long.bin", "rien", "vide/", name].map(|name| format!("Album/{name}"));
    let mut expected: Vec<String> = names.into_iter().chain(["Album/".into()]).collect();
    expected.sort();
    assert_eq!(tree(disk.path()), expected);
    let copied = disk.path().join("Album/long.bin");
    assert_eq!(fs::read(&copied).unwrap(), long());
    let modified = fs::metadata(&copied).unwrap().modified().unwrap();
    let modified = modified.duration_since(std::time::UNIX_EPOCH).unwrap();
    assert_eq!(modified.as_millis(), 1_600_000_000_000);
    assert_eq!(phone.tree(), before);

    let op = op.lock().unwrap();
    assert_eq!(op.created_files.len(), 3);
    assert_eq!(op.created_dirs.len(), 2);
    assert_eq!(op.copied_file_hashes.len(), 3);
    assert_eq!(op.copied_file_identities.len(), 3);
}

#[test]
fn a_move_from_a_phone_removes_what_it_copied_and_keeps_what_it_skipped() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let album = phone.folder("Album");
    phone.file("Album/pris.txt", b"phone");
    phone.folder("Album/plein");
    phone.file("Album/plein/seul.txt", b"seul");
    fs::create_dir(disk.path().join("Album")).unwrap();
    fs::write(disk.path().join("Album/pris.txt"), b"disk").unwrap();
    let outcome = moved(&[&album], disk.path().to_str().unwrap());
    outcome.result.clone().unwrap();
    assert_eq!(outcome.items(), [ItemOutcome::Partial]);
    assert_eq!(phone.tree(), ["Album/", "Album/pris.txt"]);
    let kept = fs::read(disk.path().join("Album/pris.txt")).unwrap();
    assert_eq!(kept, b"disk");
    let received = fs::read(disk.path().join("Album/plein/seul.txt")).unwrap();
    assert_eq!(received, b"seul");
}

#[test]
fn a_move_from_a_phone_keeps_a_folder_holding_a_file_it_did_not_list() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let album = phone.folder("Album");
    phone.file("Album/pris.txt", b"phone");
    phone.unlisted_file("Album/nouveau.txt");
    moved(&[&album], disk.path().to_str().unwrap()).done();
    assert_eq!(phone.tree(), ["Album/", "Album/nouveau.txt"]);
    assert_eq!(tree(disk.path()), ["Album/", "Album/pris.txt"]);
}

#[test]
fn a_file_of_the_computer_is_replaced_only_when_asked() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let source = phone.file("note.txt", b"phone");
    let existing = disk.path().join("note.txt");
    fs::write(&existing, b"disk").unwrap();
    let target = disk.path().to_str().unwrap();
    let skipped = copy(&[&source], target);
    assert_eq!(skipped.items(), [ItemOutcome::Skipped]);
    assert_eq!(fs::read(&existing).unwrap(), b"disk");
    let op = run(FileOpType::Copy, &[&source], target, &[&source]).done();
    assert_eq!(fs::read(&existing).unwrap(), b"phone");
    assert_eq!(op.lock().unwrap().overwritten_files.len(), 1);
    assert_eq!(tree(disk.path()), ["note.txt"]);
}

#[test]
fn a_phone_unplugged_during_a_copy_leaves_no_partial_file() {
    let disk = tempfile::tempdir().unwrap();
    for answers in 0..5 {
        let phone = Phone::plug();
        let first = phone.file("premier.bin", &long());
        let second = phone.file("second.bin", &long());
        phone.unplugged_after(answers);
        let outcome = copy(&[&first, &second], disk.path().to_str().unwrap());
        // Two entries, then two contents.
        if answers < 4 {
            assert_eq!(outcome.result.unwrap_err(), PORTABLE_DEVICE_GONE);
        } else {
            outcome.done();
        }
        let expected: &[&str] = match answers {
            0..=2 => &[],
            3 => &["premier.bin"],
            _ => &["premier.bin", "second.bin"],
        };
        assert_eq!(tree(disk.path()), expected, "{answers}");
        for name in expected {
            fs::remove_file(disk.path().join(name)).unwrap();
        }
    }
}

#[test]
fn what_a_phone_does_not_give_does_not_stop_the_others() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        let album = phone.folder("Album");
        for name in ["un.jpg", "deux.mov", "trois.jpg"] {
            phone.file(&format!("Album/{name}"), &long());
        }
        phone.refusing("Album/deux.mov");
        let target = disk.path().to_str().unwrap();
        let outcome = run(kind.clone(), &[&album], target, &[]);
        let message = outcome.result.clone().unwrap_err();
        let left = FilesNotGiven::from_message(&message).expect(&message);
        assert_eq!((left.failed, left.total), (1, 3));
        assert_eq!(left.names.len(), 1);
        assert_eq!(left.names[0].replace('\\', "/"), "Album/deux.mov");
        assert!(left.first.contains("the device failed"), "{}", left.first);
        assert_eq!(
            tree(disk.path()),
            ["Album/", "Album/trois.jpg", "Album/un.jpg"]
        );
        assert_eq!(outcome.items(), [ItemOutcome::Partial]);
        let on_phone: &[&str] = if kind == FileOpType::Move {
            &["Album/", "Album/deux.mov"]
        } else {
            &[
                "Album/",
                "Album/deux.mov",
                "Album/trois.jpg",
                "Album/un.jpg",
            ]
        };
        assert_eq!(phone.tree(), on_phone);
        let op = outcome.op.lock().unwrap();
        assert_eq!((op.processed_files, op.total_files), (2, 3));
        assert_eq!(op.processed_bytes, op.total_bytes);
        assert_eq!(op.copy_stages.verified(), op.verification_total);
    }
}

fn retried(outcome: Outcome) -> Outcome {
    outcome.items();
    let retry = outcome.op.lock().unwrap().left_out_retry().unwrap();
    let (sources, target) = (retry.sources.clone(), retry.destination.clone());
    let is_move = retry.op_type == FileOpType::Move;
    let resolutions = retry.resolutions.clone();
    let op = Arc::new(Mutex::new(retry));
    let result = FileOperationManager::perform_copy(&op, sources, target, is_move, resolutions);
    Outcome { result, op }
}

#[test]
fn a_retry_asks_a_phone_only_for_what_it_did_not_give() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        let album = phone.folder("Album");
        phone.folder("Album/Sous");
        for name in ["un.jpg", "deux.mov", "Sous/trois.jpg"] {
            phone.file(&format!("Album/{name}"), &long());
        }
        phone.refusing("Album/deux.mov");
        phone.refusing("Album/Sous/trois.jpg");
        let target = disk.path().to_str().unwrap();
        let first = run(kind.clone(), &[&album], target, &[]);
        assert!(first.result.is_err());

        phone.unplugged_after(0);
        let unplugged = retried(first);
        assert_eq!(unplugged.result, Err(PORTABLE_DEVICE_GONE.into()));

        // Plugged in again, its user is still to allow it.
        phone.unplugged_after(usize::MAX);
        phone.hiding(true);
        let unplugged = retried(unplugged);
        assert_eq!(unplugged.result, Err(PORTABLE_DEVICE_GONE.into()));

        // Its photos come as they are from here on.
        phone.hiding(false);
        phone.giving_all();
        phone.without("Album/Sous/trois.jpg");
        phone.file("Album/Sous/trois.HEIC", b"original");
        let done = retried(unplugged).done();
        assert_eq!(done.lock().unwrap().total_files, 2);
        assert_eq!(
            tree(disk.path()),
            [
                "Album/",
                "Album/Sous/",
                "Album/Sous/trois.HEIC",
                "Album/deux.mov",
                "Album/un.jpg"
            ]
        );
        if kind == FileOpType::Move {
            assert!(phone.tree().is_empty(), "{:?}", phone.tree());
        }
    }
}

#[test]
fn a_phone_unplugged_during_a_transfer_is_asked_later_for_the_rest() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        // Once its folder is listed, wherever the cable is pulled.
        let mut retries = 0;
        for answers in 2..12 {
            let phone = Phone::plug();
            let disk = tempfile::tempdir().unwrap();
            let album = phone.folder("Album");
            for name in ["un.jpg", "deux.mov", "trois.jpg"] {
                phone.file(&format!("Album/{name}"), &long());
            }
            phone.unplugged_after(answers);
            let target = disk.path().to_str().unwrap();
            let first = run(kind.clone(), &[&album], target, &[]);
            phone.unplugged_after(usize::MAX);
            let Err(error) = &first.result else { continue };
            assert_eq!(error, PORTABLE_DEVICE_GONE);
            first.items();
            // Unplugged once every file was received.
            if first.op.lock().unwrap().left_out_retry().is_none() {
                assert_eq!(tree(disk.path()).len(), 4, "{answers}");
                continue;
            }
            retries += 1;
            let done = retried(first);
            assert_eq!(done.result, Ok(()), "{answers}");
            let all = [
                "Album/",
                "Album/deux.mov",
                "Album/trois.jpg",
                "Album/un.jpg",
            ];
            assert_eq!(tree(disk.path()), all, "{answers}");
        }
        assert!(retries >= 3, "{retries}");
    }
}

#[test]
fn a_pause_frees_the_phone_and_begins_its_file_again() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let target = disk.path().to_str().unwrap();
    let source = phone.file("long.bin", &long());
    let pausing = |op: &FileOperation| phone.pausing(op.pause_flag.clone());
    prepared(FileOpType::Copy, &[&source], target, &[], pausing).done();
    assert_eq!(fs::read(disk.path().join("long.bin")).unwrap(), long());
    let reads = |phone: &Phone| {
        let requests = phone.requests().into_iter();
        requests.filter(|request| *request == "read").count()
    };
    assert_eq!(reads(&phone), 2);

    // Read back once copied elsewhere on the phone.
    let folder = phone.folder("Copies");
    phone.without_moves();
    let sent = disk.path().join("long.bin");
    let sent = sent.to_str().unwrap();
    prepared(FileOpType::Copy, &[sent], &folder, &[], pausing).done();
    prepared(FileOpType::Copy, &[&source], STORAGE, &[], pausing).done();
    assert_eq!(phone.content("Copies/long.bin").unwrap(), long());
}

/// The source stays when its copy left while the operation was paused, which is the only copy.
#[test]
fn a_moved_file_stays_when_its_copy_left_during_a_pause() {
    /// Pauses at the end of the `nth` file the phone gives, and has `lose` remove the copy.
    fn pausing(
        phone: &Phone,
        nth: usize,
        lose: impl FnOnce() + Send + 'static,
    ) -> impl FnOnce(&FileOperation) {
        let phone = phone.clone();
        move |op| {
            let pause = op.pause_flag.clone();
            phone.after_read(nth, move || {
                pause.store(true, Ordering::Relaxed);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    lose();
                    pause.store(false, Ordering::Relaxed);
                });
            });
        }
    }
    let gone = |outcome: Outcome| {
        let message = outcome.result.unwrap_err();
        assert!(message.contains(MOVED_COPY_GONE), "{message}");
    };
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let target = disk.path().to_str().unwrap();
    let copy = disk.path().join("long.bin");

    // Received, then read back on the phone.
    let source = phone.file("long.bin", &long());
    let removed = copy.clone();
    let pause = pausing(&phone, 2, move || drop(fs::remove_file(removed)));
    let outcome = prepared(FileOpType::Move, &[&source], target, &[], pause);
    if cfg!(windows) {
        // Held meanwhile: it could not be removed.
        outcome.done();
        assert_eq!(fs::read(&copy).unwrap(), long());
        assert!(phone.tree().is_empty());
    } else {
        gone(outcome);
        assert!(!copy.exists());
        assert_eq!(phone.content("long.bin").unwrap(), long());
    }

    // Sent, then read back on the phone.
    let phone = Phone::plug();
    fs::write(&copy, long()).unwrap();
    let there = phone.clone();
    let pause = pausing(&phone, 1, move || there.without("long.bin"));
    let sources = [copy.to_str().unwrap()];
    gone(prepared(FileOpType::Move, &sources, STORAGE, &[], pause));
    assert_eq!(fs::read(&copy).unwrap(), long());

    // Given, read back on the phone, then its source too.
    for replaced in [false, true] {
        let phone = Phone::plug();
        phone.without_moves();
        let folder = phone.folder("Cible");
        let source = phone.file("long.bin", &long());
        let there = phone.clone();
        let pause = pausing(&phone, 3, move || match replaced {
            true => there.replace("Cible/long.bin", b"autre"),
            false => there.without("Cible/long.bin"),
        });
        gone(prepared(FileOpType::Move, &[&source], &folder, &[], pause));
        assert_eq!(phone.content("long.bin").unwrap(), long());
    }

    // A pause that changes nothing.
    let phone = Phone::plug();
    phone.without_moves();
    let folder = phone.folder("Cible");
    let source = phone.file("long.bin", &long());
    let pause = pausing(&phone, 3, || ());
    prepared(FileOpType::Move, &[&source], &folder, &[], pause).done();
    assert_eq!(phone.tree(), ["Cible/", "Cible/long.bin"]);
}

#[test]
fn a_cancelled_copy_from_a_phone_leaves_nothing() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let source = phone.file("long.bin", &long());
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Copy,
        vec![source.clone().into()],
        Some(disk.path().into()),
        None,
    )));
    op.lock()
        .unwrap()
        .cancel_flag
        .store(true, Ordering::Relaxed);
    let target = Some(disk.path().to_path_buf());
    let result = FileOperationManager::perform_copy(&op, vec![source.into()], target, false, None);
    assert!(result.is_err());
    assert_eq!(tree(disk.path()), [""; 0]);
}

#[test]
fn a_folder_of_the_computer_is_sent_with_its_dates() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let folder = disk.path().join("Musique");
    fs::create_dir_all(folder.join("vide")).unwrap();
    fs::write(folder.join("été 日本.bin"), long()).unwrap();
    fs::write(folder.join("rien"), b"").unwrap();
    copy(&[folder.to_str().unwrap()], STORAGE).done();
    let expected = [
        "Musique/",
        "Musique/rien",
        "Musique/vide/",
        "Musique/été 日本.bin",
    ];
    assert_eq!(phone.tree(), expected);
    assert_eq!(phone.content("Musique/été 日本.bin").unwrap(), long());
    assert_eq!(tree(disk.path()).len(), 4);
}

#[test]
fn a_move_to_a_phone_removes_the_files_only_once_read_back() {
    let disk = tempfile::tempdir().unwrap();
    let folder = disk.path().join("Dossier");
    let fill = || {
        fs::create_dir_all(folder.join("sous")).unwrap();
        fs::write(folder.join("sous/a.bin"), long()).unwrap();
    };
    fill();
    let phone = Phone::plug();
    phone.corrupting();
    let outcome = moved(&[folder.to_str().unwrap()], STORAGE);
    let error = outcome.result.unwrap_err();
    assert!(error.contains(COPY_DIFFERS_FROM_SOURCE), "{error}");
    assert_eq!(phone.tree(), ["Dossier/", "Dossier/sous/"]);
    assert_eq!(fs::read(folder.join("sous/a.bin")).unwrap(), long());

    let phone = Phone::plug();
    let outcome = moved(&[folder.to_str().unwrap()], STORAGE);
    assert_eq!(outcome.items(), [ItemOutcome::Completed]);
    outcome.done();
    let expected = ["Dossier/", "Dossier/sous/", "Dossier/sous/a.bin"];
    assert_eq!(phone.tree(), expected);
    assert_eq!(tree(disk.path()), [""; 0]);
}

/// A phone holds no link. Those Windows keeps in Documents for old programs leave with their
/// folder, and only with it.
#[cfg(windows)]
#[test]
fn a_move_to_a_phone_leaves_the_links_of_a_folder_that_stays() {
    use crate::platform::{platform, windows_reparse_tests::junction, LinkTarget};
    let disk = tempfile::tempdir().unwrap();
    let folder = disk.path().join("Dossier");
    fs::create_dir(&folder).unwrap();
    for name in ["a.bin", "b.bin"] {
        fs::write(folder.join(name), long()).unwrap();
    }
    let plain = disk.path().join("plain");
    junction(&plain, disk.path());
    let music = folder.join("Ma musique");
    let parents =
        [&plain, &music].map(|path| crate::systems::path_parents::HeldParents::new(path).unwrap());
    let link = platform()
        .track_source_item(parents[0].directory(), &plain)
        .unwrap();
    let data = platform().source_link_target(&link, &link.metadata().unwrap());
    let hidden = LinkTarget::new(data.unwrap().unwrap().data().to_vec(), 0x16);
    let created = platform().create_link(parents[1].directory(), &music, &hidden, false);
    drop((created.unwrap(), link, parents));

    let phone = Phone::plug();
    phone.folder("Dossier");
    phone.file("Dossier/a.bin", b"there before");
    // `a.bin` is skipped.
    moved(&[folder.to_str().unwrap()], STORAGE).done();
    assert!(music.symlink_metadata().is_ok());
    assert!(folder.join("a.bin").exists() && !folder.join("b.bin").exists());
    phone.without("Dossier/a.bin");
    moved(&[folder.to_str().unwrap()], STORAGE).done();
    assert!(!folder.exists());
}

#[test]
fn a_file_of_a_phone_is_replaced_without_ever_losing_both() {
    let disk = tempfile::tempdir().unwrap();
    let source = disk.path().join("note.txt");
    fs::write(&source, b"nouveau").unwrap();
    let source = source.to_str().unwrap();
    let mut finished = false;
    for answers in 0..40 {
        let phone = Phone::plug();
        phone.file("Note.txt", b"ancien");
        phone.unplugged_after(answers);
        let outcome = run(FileOpType::Copy, &[source], STORAGE, &[source]);
        finished = outcome.result.is_ok();
        phone.unplugged_after(usize::MAX);
        let contents: Vec<_> = phone
            .tree()
            .iter()
            .map(|path| phone.content(path).unwrap())
            .collect();
        assert!(!contents.is_empty(), "{answers}");
        let old = contents.iter().any(|content| content == b"ancien");
        assert!(old || contents.iter().any(|content| content == b"nouveau"));
        if finished && phone.tree().len() == 1 {
            assert_eq!(phone.tree(), ["note.txt"]);
            assert_eq!(phone.content("note.txt").unwrap(), b"nouveau");
            break;
        }
    }
    assert!(finished);
}

#[test]
fn a_file_a_phone_already_has_is_skipped_without_a_decision() {
    let phone = Phone::plug();
    phone.file("note.txt", b"ancien");
    let disk = tempfile::tempdir().unwrap();
    let source = disk.path().join("NOTE.TXT");
    fs::write(&source, b"nouveau").unwrap();
    let outcome = moved(&[source.to_str().unwrap()], STORAGE);
    assert_eq!(outcome.items(), [ItemOutcome::Skipped]);
    assert_eq!(phone.content("note.txt").unwrap(), b"ancien");
    assert!(source.exists());
}

#[test]
fn what_does_not_fit_on_a_phone_is_refused_before_it_is_sent() {
    let phone = Phone::plug();
    phone.with_free(25_499);
    let disk = tempfile::tempdir().unwrap();
    let source = disk.path().join("long.bin");
    fs::write(&source, long()).unwrap();
    let outcome = copy(&[source.to_str().unwrap()], STORAGE);
    let error = outcome.result.unwrap_err();
    let missing = NotEnoughSpace::from_message(&error).expect(&error);
    assert_eq!(
        missing,
        NotEnoughSpace::new(Path::new(STORAGE), 25_500, 25_499)
    );
    assert!(!phone.requests().contains(&"write"));
}

#[test]
fn what_a_phone_gives_back_on_the_way_makes_room_for_the_rest() {
    let phone = Phone::plug();
    // It moves nothing by itself: each file is copied, then leaves.
    phone.without_moves();
    let album = phone.folder("Album");
    phone.file("Album/a.bin", &long());
    phone.file("Album/b.bin", &long());
    let target = phone.folder("Cible");
    phone.with_free(25_500);
    moved(&[&album], &target).done();
    assert_eq!(
        phone.tree(),
        [
            "Cible/",
            "Cible/Album/",
            "Cible/Album/a.bin",
            "Cible/Album/b.bin"
        ]
    );
}

#[test]
fn what_does_not_fit_on_the_computer_is_not_received() {
    let phone = Phone::plug();
    let source = phone.file("long.bin", &long());
    let disk = tempfile::tempdir().unwrap();
    let space = |free| crate::platform::VolumeSpace {
        free,
        volume: 7_002,
        compresses: false,
        shares_blocks: false,
        keeps_holes: false,
    };
    pretended::tell(disk.path(), Some(space(25_499)));
    let error = copy(&[&source], disk.path().to_str().unwrap()).result;
    let missing = NotEnoughSpace::from_message(&error.unwrap_err()).unwrap();
    let amounts = missing.amounts.unwrap();
    assert_eq!((amounts.needed, amounts.free), (25_500, 25_499));
    assert!(tree(disk.path()).is_empty());
    pretended::tell(disk.path(), Some(space(25_500)));
    copy(&[&source], disk.path().to_str().unwrap()).done();
    assert_eq!(tree(disk.path()), ["long.bin"]);
}

#[test]
fn a_move_on_a_phone_is_one_request_where_it_accepts_it() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    phone.file("Album/a.bin", &long());
    let target = phone.folder("Cible");
    let outcome = moved(&[&album], &target);
    assert_eq!(outcome.items(), [ItemOutcome::Completed]);
    outcome.done();
    assert_eq!(
        phone.tree(),
        ["Cible/", "Cible/Album/", "Cible/Album/a.bin"]
    );
    assert!(!phone.requests().contains(&"write"));

    let phone = Phone::plug();
    phone.without_moves();
    let album = phone.folder("Album");
    phone.file("Album/a.bin", &long());
    let target = phone.folder("Cible");
    moved(&[&album], &target).done();
    assert_eq!(
        phone.tree(),
        ["Cible/", "Cible/Album/", "Cible/Album/a.bin"]
    );
    assert_eq!(phone.content("Cible/Album/a.bin").unwrap(), long());
}

#[test]
fn folders_of_a_phone_merge_when_moved_on_it() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    phone.file("Album/a.txt", b"a");
    phone.file("Album/pris.txt", b"nouveau");
    let target = phone.folder("Cible");
    phone.folder("Cible/Album");
    phone.file("Cible/Album/pris.txt", b"ancien");
    moved(&[&album], &target).result.unwrap();
    let expected = [
        "Album/",
        "Album/pris.txt",
        "Cible/",
        "Cible/Album/",
        "Cible/Album/a.txt",
        "Cible/Album/pris.txt",
    ];
    assert_eq!(phone.tree(), expected);
    assert_eq!(phone.content("Cible/Album/pris.txt").unwrap(), b"ancien");
}

#[test]
fn a_copy_beside_its_source_on_a_phone_takes_a_free_name() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    let file = phone.file("Album/a.txt", b"a");
    phone.file("Album/a - Copie.txt", b"autre");
    copy(&[&file], &album).done();
    assert_eq!(phone.content("Album/a - Copie (2).txt").unwrap(), b"a");
    copy(&[&album], STORAGE).done();
    assert_eq!(phone.content("Album - Copie/a.txt").unwrap(), b"a");
    moved(&[&album], STORAGE).result.unwrap();
    assert_eq!(phone.content("Album/a.txt").unwrap(), b"a");
}

#[test]
fn transfers_a_phone_cannot_take_are_refused_before_any_write() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    let inner = phone.folder("Album/dedans");
    let file = phone.file("Album/a.txt", b"a");
    let before = phone.tree();
    for (sources, target, expected) in [
        (vec![album.as_str()], inner.as_str(), "is inside source"),
        (vec![&album, &file], STORAGE, "Overlapping"),
        (vec![&file], "mtp://Phone/Interne/absent", "Cannot hold"),
        (vec![&file], file.as_str(), "Cannot hold"),
    ] {
        let error = copy(&sources, target).result.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(phone.tree(), before);
}

#[test]
fn sources_of_a_phone_that_hold_one_another_are_refused() {
    let phone = Phone::plug();
    let target = phone.folder("Cible");
    for folder in ["DCIM", "DCIM/Été", "DCIM2"] {
        phone.folder(folder);
    }
    let path = |name: &str| format!("{STORAGE}/{name}");
    for (first, second) in [
        ("DCIM", "DCIM/Été"),
        ("DCIM/Été", "DCIM"),
        ("DCIM/Été", "dcim/été"),
        ("dcim/", "DCIM"),
    ] {
        let outcome = copy(&[&path(first), &path(second)], &target);
        let message = outcome.result.unwrap_err();
        assert!(message.contains(OVERLAPPING_SOURCES), "{message}");
    }
    assert!(phone.content("Cible/DCIM").is_none());
    copy(&[&path("DCIM"), &path("DCIM2")], &target).done();
}

#[test]
fn a_deletion_on_a_phone_goes_through_its_folders_and_spares_the_rest() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    phone.folder("Album/sous");
    phone.file("Album/sous/a.txt", b"a");
    phone.file("Albums.txt", b"b");
    let disk = tempfile::tempdir().unwrap();
    let local = disk.path().join("local.txt");
    fs::write(&local, b"local").unwrap();
    let sources = vec![
        PathBuf::from(&album),
        "mtp://Phone/Interne/absent".into(),
        local.clone(),
    ];
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Delete,
        sources.clone(),
        None,
        None,
    )));
    let result = FileOperationManager::perform_delete(&op, sources.clone());
    let outcome = Outcome { result, op };
    assert_eq!(outcome.items(), [ItemOutcome::Completed; 3]);
    assert_eq!(phone.tree(), ["Albums.txt"]);
    assert!(!local.exists());

    let refused = FileOperationManager::perform_trash(&outcome.op, sources);
    assert!(refused.unwrap_err().contains("no trash"));
}

#[test]
fn a_deletion_goes_around_what_the_phone_refuses() {
    use crate::models::error::DeleteBatchFailure;
    let delete = |album: &str| {
        let sources = vec![PathBuf::from(album)];
        let operation = FileOperation::new(FileOpType::Delete, sources.clone(), None, None);
        let op = Arc::new(Mutex::new(operation));
        let result = FileOperationManager::perform_delete(&op, sources);
        Outcome { result, op }
    };
    let phone = Phone::plug();
    let album = phone.folder("Album");
    phone.folder("Album/sub");
    phone.folder("Album/other");
    for file in ["Album/a", "Album/sub/b", "Album/sub/c", "Album/other/d"] {
        phone.file(file, b"content");
    }
    phone.refusing("Album/sub/b");
    let outcome = delete(&album);
    assert_eq!(outcome.items(), [ItemOutcome::Failed]);
    // The folders that hold it stay: the phone would remove them with it.
    assert_eq!(phone.tree(), ["Album/", "Album/sub/", "Album/sub/b"]);
    let report = DeleteBatchFailure::from_message(&outcome.result.unwrap_err()).unwrap();
    let name = Path::new("Album/sub/b").to_string_lossy();
    assert_eq!(report.names, [name]);
    assert_eq!((report.failed, report.total), (1, None));
    assert!(!report.unfinished);

    // Unplugged once it refused another one, the rest is not said deleted.
    phone.file("Album/sub/z", b"content");
    phone.refusing("Album/sub/z");
    phone.unplugged_after(4);
    let report = delete(&album).result.unwrap_err();
    let report = DeleteBatchFailure::from_message(&report).unwrap();
    assert!(report.unfinished);
    assert_eq!(report.names[0], Path::new("Album/sub/z").to_string_lossy());
    phone.unplugged_after(usize::MAX);
    phone.giving_all();
    assert_eq!(delete(&album).result, Ok(()));
    assert_eq!(phone.tree(), Vec::<String>::new());
}

#[test]
fn conflicts_are_listed_across_the_computer_and_the_phone() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    phone.file("Album/a.txt", b"phone");
    phone.file("Album/libre.txt", b"phone");
    let disk = tempfile::tempdir().unwrap();
    let local = disk.path().join("Album");
    fs::create_dir(&local).unwrap();
    fs::write(local.join("a.txt"), b"disk").unwrap();
    let names = |conflicts: Vec<ConflictEntry>| -> Vec<(String, String, String)> {
        conflicts
            .into_iter()
            .map(|entry| (entry.name, entry.source.path, entry.target.path))
            .collect()
    };
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let to_disk = check_conflicts(&[PathBuf::from(&album)], disk.path()).unwrap();
    assert_eq!(to_disk[1].source.size, 5);
    assert_eq!(to_disk[1].target.size, 4);
    let expected = [
        ("Album".into(), album.clone(), text(&local)),
        (
            "a.txt".into(),
            format!("{album}/a.txt"),
            text(&local.join("a.txt")),
        ),
    ];
    assert_eq!(names(to_disk), expected);
    let to_phone = check_conflicts(std::slice::from_ref(&local), Path::new(STORAGE)).unwrap();
    let reversed = expected.map(|(name, phone, disk)| (name, disk, phone));
    assert_eq!(names(to_phone), reversed);
    let beside = check_conflicts(&[PathBuf::from(&album)], Path::new(STORAGE)).unwrap();
    assert!(beside.is_empty());
    assert!(crate::commands::ops::is_self_transfer(
        Path::new(&album),
        Path::new(STORAGE)
    ));
}

#[test]
fn only_a_copy_from_a_phone_can_be_undone() {
    use crate::models::transaction::UndoBlock;
    let phone = Phone::plug();
    let source = phone.file("a.txt", b"a");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let disk = tempfile::tempdir().unwrap();
    let local = disk.path().to_str().unwrap();
    let history = Arc::new(HistoryManager::default());
    let recorded = |kind: FileOpType, source: &str, target: &str| {
        let outcome = run(kind, &[source], target, &[]);
        outcome.result.clone().unwrap();
        let op = outcome.op.lock().unwrap();
        (super::super::execution::portable_reach(&op), phone.tree())
    };
    use crate::models::transaction::HistoryReach;
    assert_eq!(
        recorded(FileOpType::Copy, &source, local).0,
        HistoryReach::UndoOnly
    );
    let sent = disk.path().join("b.txt");
    fs::write(&sent, b"b").unwrap();
    assert_eq!(
        recorded(FileOpType::Copy, sent.to_str().unwrap(), STORAGE).0,
        HistoryReach::PortableBarrier
    );
    fs::remove_file(disk.path().join("a.txt")).unwrap();
    assert_eq!(
        recorded(FileOpType::Move, &source, local).0,
        HistoryReach::PortableBarrier
    );
    let entry =
        crate::models::Transaction::new(crate::models::TransactionType::Copy, Default::default())
            .with_reach(HistoryReach::PortableBarrier);
    history.push(entry);
    assert_eq!(history.summary().undo_blocked, Some(UndoBlock::Portable));
    let undone = runtime.block_on(crate::commands::ops::undo_last_action(&history));
    assert!(undone.is_err());
}

#[test]
fn what_a_transfer_prepares_is_counted_as_it_is_found() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    fs::create_dir(disk.path().join("album")).unwrap();
    for name in ["a", "b"] {
        fs::write(disk.path().join("album").join(name), name).unwrap();
    }
    let album = disk.path().join("album");
    let examined = |outcome: Outcome| {
        let op = outcome.done();
        let op = op.lock().unwrap();
        op.examined.load(Ordering::Relaxed)
    };
    // The folder and its two files, each way and on the phone.
    assert_eq!(examined(copy(&[album.to_str().unwrap()], STORAGE)), 3);
    let on_phone = format!("{STORAGE}/album");
    let back = disk.path().join("back");
    fs::create_dir(&back).unwrap();
    assert_eq!(examined(copy(&[&on_phone], back.to_str().unwrap())), 3);
    let other = phone.folder("Other");
    assert_eq!(examined(copy(&[&on_phone], &other)), 3);
    let again = disk.path().join("again");
    fs::create_dir(&again).unwrap();
    let on_disk = copy(&[album.to_str().unwrap()], again.to_str().unwrap());
    assert_eq!(examined(on_disk), 3);
}
