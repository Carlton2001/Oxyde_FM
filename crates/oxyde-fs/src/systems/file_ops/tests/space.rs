//! What is compared with the free space a volume pretends to have.
use super::*;
use std::fs;

const TARGET: u64 = 9_001;
const ELSEWHERE: u64 = 9_002;

fn volume(volume: u64, free: u64) -> VolumeSpace {
    VolumeSpace {
        free,
        volume,
        compresses: false,
        shares_blocks: false,
        keeps_holes: false,
    }
}

/// A folder of sources on its own volume, and a target.
struct Transfer {
    sources: tempfile::TempDir,
    target: tempfile::TempDir,
    /// Each with its size, and that of the file it replaces.
    files: Vec<(PathBuf, u64, Option<u64>)>,
    mounted: Vec<PathBuf>,
    is_move: bool,
}

impl Transfer {
    fn new(files: &[(&str, u64, Option<u64>)]) -> Self {
        let (sources, target) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        pretended::tell(sources.path(), Some(volume(ELSEWHERE, 0)));
        let write = |path: PathBuf, size: u64| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![1; size as usize]).unwrap();
        };
        for (name, size, replaced) in files {
            write(sources.path().join(name), *size);
            if let Some(replaced) = replaced {
                write(target.path().join(name), *replaced);
            }
        }
        let files = files.iter();
        Self {
            files: files
                .map(|(name, size, replaced)| (name.into(), *size, *replaced))
                .collect(),
            sources,
            target,
            mounted: Vec::new(),
            is_move: false,
        }
    }

    /// What lacks when the target tells `space`: the bytes needed and those free.
    fn lacks(&self, space: Option<VolumeSpace>) -> Option<(u64, u64)> {
        pretended::tell(self.target.path(), space);
        let missing = self.missing()?;
        let amounts = missing.amounts.unwrap();
        Some((amounts.needed, amounts.free))
    }

    fn missing(&self) -> Option<NotEnoughSpace> {
        let op = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
        let folder = fs::canonicalize(self.target.path()).unwrap();
        let places: Vec<_> = self
            .files
            .iter()
            .map(|(name, ..)| folder.join(name))
            .collect();
        let target = Target {
            op: &Arc::new(Mutex::new(op)),
            folder: &folder,
            mounted: self.mounted.clone(),
            is_move: self.is_move,
        };
        let total = self.files.iter().map(|(_, size, _)| size).sum();
        let missing = target.missing(total, || {
            let files = self.files.iter().zip(&places);
            files.map(|((name, size, replaced), destination)| Incoming {
                source: self.sources.path().join(name),
                volume: Some(ELSEWHERE),
                size: *size,
                destination,
                replaces: replaced.is_some(),
            })
        });
        missing.unwrap()
    }
}

#[test]
fn a_copy_that_fits_exactly_starts_and_one_byte_more_does_not() {
    let copy = Transfer::new(&[("a", 6000, None), ("new/b", 5000, None)]);
    assert_eq!(copy.lacks(Some(volume(TARGET, 11_000))), None);
    assert_eq!(
        copy.lacks(Some(volume(TARGET, 10_999))),
        Some((11_000, 10_999))
    );
    assert_eq!(copy.lacks(Some(volume(TARGET, 0))), Some((11_000, 0)));
}

#[test]
fn what_a_volume_does_not_tell_or_may_compress_stops_nothing() {
    let copy = Transfer::new(&[("a", 60_000, None)]);
    assert_eq!(copy.lacks(None), None);
    let compressing = VolumeSpace {
        compresses: true,
        ..volume(TARGET, 10)
    };
    assert_eq!(copy.lacks(Some(compressing)), None);
    // Only one of its folders compresses, where the file goes.
    let copy = Transfer::new(&[("packed/a", 60_000, Some(1))]);
    pretended::tell(&copy.target.path().join("packed"), Some(compressing));
    assert_eq!(copy.lacks(Some(volume(TARGET, 10))), None);
}

#[test]
fn a_replaced_file_stays_until_the_new_one_is_written() {
    // Each needs its room for a moment, then gives back at least as much.
    let sizes = Some(1 << 20);
    let copy = Transfer::new(&[("a", 1 << 20, sizes), ("b", 1 << 20, sizes)]);
    assert_eq!(copy.lacks(Some(volume(TARGET, 1 << 20))), None);
    let lacks = copy.lacks(Some(volume(TARGET, (1 << 20) - 1)));
    assert_eq!(lacks, Some((1 << 20, (1 << 20) - 1)));
    // What comes first finds no room given back yet.
    let copy = Transfer::new(&[("a", 1 << 20, None), ("b", 1 << 20, sizes)]);
    assert!(copy.lacks(Some(volume(TARGET, 1 << 20))).is_some());
    let copy = Transfer::new(&[("a", 1 << 20, sizes), ("b", 1 << 20, None)]);
    assert_eq!(copy.lacks(Some(volume(TARGET, 1 << 20))), None);
}

#[test]
fn inside_a_volume_only_real_copies_need_room() {
    let mut transfer = Transfer::new(&[("a", 60_000, None)]);
    pretended::tell(transfer.sources.path(), Some(volume(TARGET, 0)));
    assert_eq!(transfer.lacks(Some(volume(TARGET, 10))), Some((60_000, 10)));
    let sharing = VolumeSpace {
        shares_blocks: true,
        ..volume(TARGET, 10)
    };
    assert_eq!(transfer.lacks(Some(sharing)), None);
    transfer.is_move = true;
    assert_eq!(transfer.lacks(Some(volume(TARGET, 10))), None);
    // From another volume, a move is a copy, and no block is shared.
    pretended::tell(transfer.sources.path(), Some(volume(ELSEWHERE, 0)));
    assert_eq!(transfer.lacks(Some(sharing)), Some((60_000, 10)));
}

#[test]
fn what_a_move_renames_gives_its_room_back_first() {
    let transfer = Transfer::new(&[("far/a", 1 << 20, None), ("near/b", 10, Some(1 << 20))]);
    let near = transfer.sources.path().join("near");
    pretended::tell(&near, Some(volume(TARGET, 0)));
    assert!(transfer.lacks(Some(volume(TARGET, 100))).is_some());
    // Told apart by their identity: these two sources have the same.
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        Vec::new(),
        None,
        None,
    )));
    let folder = fs::canonicalize(transfer.target.path()).unwrap();
    let places = [folder.join("a"), folder.join("near/b")];
    let target = Target {
        op: &op,
        folder: &folder,
        mounted: Vec::new(),
        is_move: true,
    };
    let missing = target.missing((1 << 20) + 10, || {
        [("far/a", ELSEWHERE, 1 << 20), ("near/b", TARGET, 10)]
            .into_iter()
            .zip(&places)
            .map(|((name, volume, size), destination)| Incoming {
                source: transfer.sources.path().join(name),
                volume: Some(volume),
                size,
                destination,
                replaces: name == "near/b",
            })
    });
    assert_eq!(missing.unwrap(), None);
}

#[test]
fn small_files_are_told_but_never_decide() {
    let small: Vec<String> = (0..20).map(|number| format!("small{number}")).collect();
    let mut files: Vec<_> = small
        .iter()
        .map(|name| (name.as_str(), 1000, None))
        .collect();
    let copy = Transfer::new(&files);
    assert_eq!(copy.lacks(Some(volume(TARGET, 5000))), None);
    files.push(("large", 6000, None));
    let copy = Transfer::new(&files);
    assert_eq!(copy.lacks(Some(volume(TARGET, 5000))), Some((26_000, 5000)));
}

fn told(folder: &Path, needed: u64, free: u64) -> NotEnoughSpace {
    let mount = platform().volumes().mounted_at(folder);
    NotEnoughSpace::new(folder, needed, free).mounted(mount.as_deref())
}

#[test]
fn a_volume_mounted_in_the_target_counts_apart() {
    let mut copy = Transfer::new(&[("a", 6000, None), ("disk/b", 5000, Some(1))]);
    let disk = fs::canonicalize(copy.target.path().join("disk")).unwrap();
    pretended::tell(&disk, Some(volume(ELSEWHERE, 4999)));
    copy.mounted = vec![disk.clone()];
    pretended::tell(copy.target.path(), Some(volume(TARGET, 100_000)));
    let missing = copy.missing().unwrap();
    assert_eq!(missing, told(&disk, 5000, 4999));
    pretended::tell(&disk, Some(volume(ELSEWHERE, 5000)));
    assert_eq!(copy.missing(), None);
    // Neither has room for all, and each has enough for its own.
    assert_eq!(copy.lacks(Some(volume(TARGET, 6000))), None);
}

#[cfg(target_os = "linux")]
#[test]
fn the_holes_of_a_source_need_no_room_where_they_are_kept() {
    let copy = Transfer::new(&[("a", 5000, None)]);
    let source = copy.sources.path().join("a");
    let file = fs::File::options().write(true).open(&source).unwrap();
    file.set_len(1 << 30).unwrap();
    let mut sparse = copy;
    sparse.files[0].1 = 1 << 30;
    let keeping = VolumeSpace {
        keeps_holes: true,
        ..volume(TARGET, 1 << 20)
    };
    assert_eq!(sparse.lacks(Some(keeping)), None);
    let lacks = sparse.lacks(Some(volume(TARGET, 1 << 20)));
    assert_eq!(lacks, Some((1 << 30, 1 << 20)));
}

#[test]
fn a_volume_that_does_not_answer_is_left_after_a_while() {
    fn never(_: &Path) -> Option<VolumeSpace> {
        std::thread::sleep(PATIENCE * 2);
        None
    }
    let started = Instant::now();
    let cancelled = AtomicBool::new(true);
    assert_eq!(patiently(&cancelled, Path::new("/"), never), None);
    assert!(started.elapsed() < PATIENCE);
}

#[test]
fn an_archive_too_large_is_opened_again_once_there_is_room() {
    let target = tempfile::tempdir().unwrap();
    pretended::tell(target.path(), Some(volume(TARGET, 10_000)));
    let operation = FileOperation::new(
        FileOpType::Extract,
        vec!["photos.zip".into()],
        Some("photos".into()),
        None,
    );
    let op = Arc::new(Mutex::new(operation.asking_about_failures()));
    let mut announced = Announced::default();
    for size in [1000, 6000, 5000] {
        announced.add(size);
    }
    // The small one may cost nothing, but is part of what is told.
    let missing = announced.check(&op, target.path()).unwrap_err();
    assert_eq!(missing, told(target.path(), 12_000, 10_000));

    let mut tries = 0;
    let opened = std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            FileOperationManager::with_room(&op, || {
                tries += 1;
                op.lock().unwrap().total_bytes += 12_000;
                let checked = announced.check(&op, target.path());
                checked.map_err(|missing| missing.to_string())
            })
        });
        let questions = op.lock().unwrap().questions.clone();
        let item = loop {
            if let Some(item) = questions.shown() {
                break item;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(item.source, Path::new("photos.zip"));
        assert_eq!(item.destination, Path::new("photos"));
        pretended::tell(target.path(), Some(volume(TARGET, 11_000)));
        let retry = crate::systems::file_ops::FailureAnswer::Retry;
        assert!(questions.answer(item.question, retry));
        work.join().unwrap()
    });
    assert_eq!((opened, tries), (Ok(()), 2));
    // Counted once.
    assert_eq!(op.lock().unwrap().total_bytes, 12_000);

    // Gone on anyway, it is no longer compared, and a volume then full does not offer it.
    let insisting = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    let insisting = Arc::new(Mutex::new(insisting.asking_about_failures()));
    let answer = |answer, anyway| {
        let questions = insisting.lock().unwrap().questions.clone();
        let item = loop {
            if let Some(item) = questions.shown() {
                break item;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(item.anyway, anyway);
        assert!(questions.answer(item.question, answer));
    };
    let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
    pretended::tell(target.path(), Some(volume(TARGET, 10_000)));
    let opened = std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            let mut written = 0;
            FileOperationManager::with_room(&insisting, || {
                let checked = announced.check(&insisting, target.path());
                checked.map_err(|missing| missing.to_string())?;
                written += 1;
                match written {
                    1 => Err(FileOperationManager::stopped_by(
                        &insisting,
                        target.path(),
                        &full,
                    )),
                    _ => Ok(written),
                }
            })
        });
        answer(crate::systems::file_ops::FailureAnswer::Anyway, true);
        answer(crate::systems::file_ops::FailureAnswer::Retry, false);
        work.join().unwrap()
    });
    assert_eq!(opened, Ok(2));

    // An archive may be listed as it is written, until nearly all the room is taken.
    let mut late = Announced::default();
    late.add(6000);
    late.begin();
    late.add(6000);
    pretended::tell(target.path(), Some(volume(TARGET, 100)));
    assert_eq!(late.check(&op, target.path()), Ok(()));

    // Any other error ends it.
    let failed = FileOperationManager::with_room(&op, || Err::<(), _>("refused".to_string()));
    assert_eq!(failed, Err("refused".into()));

    // Full on the way: what is missing is not known.
    let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
    let full = FileOperationManager::stopped_by(&op, target.path(), &full);
    assert_eq!(
        NotEnoughSpace::from_message(&full),
        Some(told(target.path(), 0, 0))
    );
    let other = std::io::Error::other("refused");
    let other = FileOperationManager::stopped_by(&op, target.path(), &other);
    assert_eq!(other, "refused");
}
