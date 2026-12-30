//! What leaves an archive for the closed folder: a whole one decoded in a private folder, which
//! `mine` stands for, and items taken from a view.
use super::*;
use crate::models::error::MemberLeft;
use crate::systems::file_ops::archives::{ArchiveViewLinks, Leaving};

const ARCHIVE: &str = "album.zip";

/// Extracts the item `name` as the archive side does. Returns its place.
fn extract(
    files: &Files,
    name: &str,
    system: &Arc<System>,
    answer: impl FnMut(&FailedItem) -> Option<FailureAnswer>,
) -> (Result<PathBuf, String>, Vec<FailedItem>, FileOperation) {
    let item = files.mine(name);
    let place = files.there(name);
    let archive = vec![files.closed.root.path().join(ARCHIVE)];
    let operation = files.operation(FileOpType::Extract, archive, place.clone(), system);
    let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
    let work = || {
        assert!(FileOperationManager::extracts_aside(
            &operation,
            &place,
            item.is_dir()
        )?);
        let folder = place.parent().unwrap();
        FileOperationManager::bring_extracted(&operation, &item, folder, Default::default())
    };
    let (brought, asked) = answering(&operation, work, answer);
    let operation = operation.lock().unwrap().clone();
    (brought, asked, operation)
}

/// A folder of a private one, with files at two levels.
fn album() -> Files {
    let files = Files::new(&[]);
    fs::create_dir_all(files.mine("album/below")).unwrap();
    for name in ["album/first", "album/below/second"] {
        fs::write(files.mine(name), name).unwrap();
    }
    files
}

#[test]
fn an_extraction_asks_first_then_brings_all_of_it() {
    let files = album();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let (brought, asked, operation) = extract(&files, "album", &system, |item| {
        assert!(item.administrator && !item.retry && !item.others);
        assert_eq!(item.step, FailedStep::Extraction);
        assert!(item.source.ends_with(ARCHIVE));
        assert!(files.closed.names().is_empty());
        Some(AGREES)
    });
    assert_eq!(brought.unwrap(), files.there("album"));
    assert_eq!((asked.len(), system.asked()), (1, 1));
    assert_eq!(content(&files.closed.folder()), content(files.mine.path()));
    assert_eq!((operation.processed_files, operation.total_files), (2, 2));
    // Shown in its archive, not in the private folder.
    let shown = operation.display_current_file().unwrap();
    assert!(shown.contains(ARCHIVE), "{shown}");
}

#[test]
fn an_extraction_refused_by_the_user_does_nothing() {
    let files = album();
    let declined = System::new(&files.closed, [Err(AdministratorError::Declined)]);
    let mut answers = [Some(AGREES), None].into_iter();
    let (brought, asked, _) = extract(&files, "album", &declined, |_| answers.next().unwrap());
    assert_eq!(brought.unwrap_err(), "error_access_denied");
    assert_eq!(asked.len(), 2);
    assert!(files.closed.names().is_empty());
}

#[test]
fn a_taken_name_leaves_what_has_it() {
    let files = album();
    files.closed.opened(|| {
        fs::create_dir(files.there("album")).unwrap();
        fs::write(files.there("album/mine"), "").unwrap();
    });
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let (brought, ..) = extract(&files, "album", &system, |_| Some(AGREES));
    assert_eq!(brought.unwrap(), files.there("album (2)"));
    let there = content(&files.closed.folder());
    let before = there.keys().filter(|path| path.starts_with("album"));
    assert_eq!(before.count(), 2);
    assert!(files.there("album (2)/below/second").is_file());
}

#[test]
fn an_only_file_goes_alone() {
    let files = Files::new(&["report.txt"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let (brought, ..) = extract(&files, "report.txt", &system, |_| Some(AGREES));
    assert_eq!(brought.unwrap(), files.there("report.txt"));
    assert_eq!(files.inside_now(), same(&["report.txt"]));
}

/// What was there before is not concerned.
#[test]
fn an_extraction_stopped_midway_leaves_nothing() {
    for cancels in [true, false] {
        let files = album();
        files
            .closed
            .opened(|| fs::write(files.there("kept"), "kept").unwrap());
        // More than one batch: the first is already kept.
        for number in 0..70 {
            fs::write(files.mine(&format!("album/{number}")), "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("first", files.mine("album/link")).unwrap();
        let system = System::new(&files.closed, []);
        let cancel = Arc::new(Mutex::new(None::<Arc<AtomicBool>>));
        let seen = cancel.clone();
        let mut copies = 0;
        let side = Side::new(&files.closed).with(move |path| {
            copies += usize::from(path.extension().is_none() && !path.is_dir());
            (copies == 68).then(|| {
                if cancels {
                    let cancel = seen.lock().unwrap();
                    cancel.as_ref().unwrap().store(true, Ordering::Relaxed);
                    return io::Error::from(io::ErrorKind::Interrupted).into();
                }
                refused()
            })
        });
        system.answers.lock().unwrap().push_back(Ok(Arc::new(side)));
        let item = files.mine("album");
        let archive = vec![files.closed.root.path().join(ARCHIVE)];
        let place = files.there("album");
        let operation = files.operation(FileOpType::Extract, archive, place.clone(), &system);
        *cancel.lock().unwrap() = Some(operation.cancel_flag.clone());
        let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
        let work = || {
            FileOperationManager::extracts_aside(&operation, &place, true)?;
            let folder = files.closed.folder();
            FileOperationManager::bring_extracted(&operation, &item, &folder, Default::default())
        };
        let (brought, asked) = answering(&operation, work, |item| {
            item.administrator.then_some(AGREES)
        });
        brought.unwrap_err();
        // The file that failed was asked about in its turn, and the user stopped there.
        assert_eq!(asked.len(), if cancels { 1 } else { 2 });
        assert_eq!(files.closed.names(), ["kept"], "cancelled: {cancels}");
        assert!(operation.lock().unwrap().created_files.is_empty());
    }
}

/// The user may add one kind of item to the closed folder, not the other.
struct Refuses {
    folders: bool,
    system: Arc<System>,
}

impl Authority for Refuses {
    fn reach(&self, change: ProtectedChange<'_>) -> bool {
        let own = |folder: &Path| folder.ends_with("closed");
        let allowed = match change {
            ProtectedChange::AddFile { folder } => own(folder) && self.folders,
            ProtectedChange::AddFolder { folder } => own(folder) && !self.folders,
            _ => false,
        };
        !allowed && self.system.reach(change)
    }

    fn ask(
        &self,
        folder: &Path,
        owner: Option<u64>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Arc<dyn crate::platform::Administrator>, AdministratorError> {
        self.system.ask(folder, owner, cancel)
    }
}

#[test]
fn a_stop_takes_back_where_only_one_kind_is_refused() {
    for (name, folders) in [("album", true), ("report.txt", false)] {
        let files = album();
        fs::write(files.mine("report.txt"), "report").unwrap();
        let system = System::new(&files.closed, []);
        let place = files.there(name);
        let archive = vec![files.closed.root.path().join(ARCHIVE)];
        let mut operation = files.operation(FileOpType::Extract, archive, place.clone(), &system);
        operation.agreement = Arc::new(Agreement::under(Arc::new(Refuses {
            folders,
            system: system.clone(),
        })));
        // Cancelled as the last copy is made.
        let cancel = operation.cancel_flag.clone();
        let side = Side::new(&files.closed).with(move |path| {
            if path.ends_with("second") || path.ends_with("report.txt") {
                cancel.store(true, Ordering::Relaxed);
            }
            None
        });
        system.answers.lock().unwrap().push_back(Ok(Arc::new(side)));
        let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
        let work = || {
            FileOperationManager::extracts_aside(&operation, &place, folders)?;
            let (item, folder) = (files.mine(name), files.closed.folder());
            FileOperationManager::bring_extracted(&operation, &item, &folder, Default::default())
        };
        let (brought, _) = answering(&operation, work, |item| {
            item.administrator.then_some(AGREES)
        });
        brought.unwrap_err();
        assert!(
            files.closed.names().is_empty(),
            "{:?}",
            files.closed.names()
        );
    }
}

/// A file that cannot be brought is left out, named as its archive does.
#[test]
fn a_file_that_cannot_be_brought_is_left_out() {
    let files = album();
    let side = Side::new(&files.closed).with(|path| path.ends_with("second").then(refused));
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let (brought, asked, operation) = extract(&files, "album", &system, |item| {
        if item.administrator {
            return Some(AGREES);
        }
        assert!(item.retry && item.others);
        Some(FailureAnswer::Skip)
    });
    assert_eq!(brought.unwrap(), files.there("album"));
    assert_eq!(asked.len(), 2);
    let error = operation.without_left_out().unwrap_err();
    let left = FilesNotGiven::from_message(&error).unwrap();
    assert!(left.skipped && left.names.len() == 1, "{left:?}");
    assert_eq!(Path::new(&left.names[0]), Path::new("album/below/second"));
    let source = &operation.left_out.files[0].0;
    assert!(source.ends_with(Path::new(ARCHIVE).join("below/second")));
    assert!(files.there("album/first").is_file());
    assert!(!files.there("album/below/second").exists());
}

/// What is decoded stays: the user makes some room, and the copy goes on.
#[test]
fn a_volume_that_fills_up_is_waited_for() {
    let files = album();
    let mut fills = 2;
    let side = Side::new(&files.closed).with(move |path| {
        let second = path.ends_with("second") && fills > 0;
        second.then(|| {
            fills -= 1;
            io::Error::from(io::ErrorKind::StorageFull).into()
        })
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let (brought, asked, _) = extract(&files, "album", &system, |item| {
        if item.administrator {
            return Some(AGREES);
        }
        assert!(item.retry && !item.others && !item.anyway);
        assert_eq!(item.step, FailedStep::Extraction);
        assert!(item
            .source
            .ends_with(Path::new(ARCHIVE).join("below/second")));
        assert!(item.destination.ends_with("closed/album/below"));
        assert!(!item.cause.contains(&*files.mine.path().to_string_lossy()));
        Some(FailureAnswer::Retry)
    });
    assert_eq!(brought.unwrap(), files.there("album"));
    assert_eq!((asked.len(), system.asked()), (3, 1));
    assert_eq!(content(&files.closed.folder()), content(files.mine.path()));

    // Nobody makes any: all that was brought goes.
    let files = album();
    let side = Side::new(&files.closed).with(|path| {
        let full = || io::Error::from(io::ErrorKind::StorageFull).into();
        path.ends_with("second").then(full)
    });
    let system = System::new(&files.closed, [Ok(Arc::new(side))]);
    let answer = |item: &FailedItem| item.administrator.then_some(AGREES);
    let (brought, ..) = extract(&files, "album", &system, answer);
    brought.unwrap_err();
    assert!(files.closed.names().is_empty());
}

/// Those that would keep the user from reading what is decoded only go to the copies.
#[cfg(unix)]
#[test]
fn the_permissions_of_the_archive_go_to_the_copies() {
    use std::os::unix::fs::MetadataExt;
    let files = album();
    let item = files.mine("album");
    let given = [("first", 0), ("below/second", 0o444), ("below", 0o500)];
    let modes = given.map(|(name, mode)| (item.join(name), mode));
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let place = files.there("album");
    let archive = vec![files.closed.root.path().join(ARCHIVE)];
    let operation = files.operation(FileOpType::Extract, archive, place.clone(), &system);
    let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
    let work = || {
        FileOperationManager::extracts_aside(&operation, &place, true)?;
        let folder = files.closed.folder();
        FileOperationManager::bring_extracted(&operation, &item, &folder, modes.into())
    };
    answering(&operation, work, |_| Some(AGREES)).0.unwrap();
    for (name, mode) in given {
        let made = place.join(name).metadata().unwrap();
        assert_eq!(made.mode() & 0o777, mode, "{name}");
        assert_ne!(item.join(name).metadata().unwrap().mode() & 0o400, 0);
    }
    super::super::set_mode(&place.join("below"), 0o700);
}

#[cfg(unix)]
#[test]
fn an_extraction_brings_its_links() {
    let files = album();
    std::os::unix::fs::symlink("below/second", files.mine("album/link")).unwrap();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let (brought, asked, _) = extract(&files, "album", &system, |_| Some(AGREES));
    let link = brought.unwrap().join("link");
    assert_eq!(fs::read_link(link).unwrap(), Path::new("below/second"));
    assert_eq!(asked.len(), 1);
}

/// The free space the volumes tell counts twice when the private folder is on that of the
/// destination.
#[test]
fn an_extraction_needs_room_on_both_volumes() {
    use crate::models::error::NotEnoughSpace;
    use crate::platform::VolumeSpace;
    use crate::systems::file_ops::space::{pretended, Announced};
    let files = Files::new(&[]);
    let tell = |folder: &Path, volume, free| {
        let space = VolumeSpace {
            free,
            volume,
            shares_blocks: false,
            keeps_holes: false,
            compresses: false,
        };
        pretended::tell(folder, Some(space));
    };
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let place = files.there("album");
    let operation = files.operation(FileOpType::Extract, Vec::new(), place.clone(), &system);
    let operation = Arc::new(Mutex::new(operation.asking_about_failures()));
    let work = || FileOperationManager::extracts_aside(&operation, &place, true);
    assert!(answering(&operation, work, |_| Some(AGREES)).0.unwrap());
    let mut announced = Announced::default();
    announced.add(100_000);
    let lacks = |private: (u64, u64), there: (u64, u64)| -> Option<NotEnoughSpace> {
        tell(files.mine.path(), private.0, private.1);
        tell(&files.closed.folder(), there.0, there.1);
        announced.check(&operation, files.mine.path()).err()
    };
    assert!(lacks((91, 100_000), (92, 100_000)).is_none());
    let there = lacks((91, 100_000), (92, 99_999)).unwrap();
    assert!(Path::new(&there.folder).ends_with("closed"));
    assert!(lacks((91, 99_999), (92, 100_000)).is_some());
    assert!(lacks((91, 199_999), (91, 199_999)).is_some());
    assert!(lacks((91, 200_000), (91, 200_000)).is_none());
}

/// A view in which the files of six bytes stand for links.
#[derive(Debug)]
struct Links;

impl ArchiveViewLinks for Links {
    fn size(&self) -> u64 {
        6
    }
    fn leaving(&self, _: &fs::File, _: &Path) -> io::Result<Option<Leaving>> {
        let target = crate::platform::platform().relative_link("first", false);
        Ok(Some(Leaving::Link(target)))
    }
    fn entering(
        &self,
        _: &Path,
        _: &crate::platform::LinkTarget,
        _: Option<&Path>,
    ) -> io::Result<Option<Vec<u8>>> {
        unreachable!("nothing enters an archive here")
    }
}

/// Copies `names` out of a view that `mine` stands for.
fn take(files: &Files, names: &[&str], system: &Arc<System>) -> Run {
    let mut operation = files.brings(FileOpType::Copy, names, system);
    let archive = files.closed.root.path().join(ARCHIVE);
    operation.set_archive_path_mappings(vec![(files.mine.path().to_path_buf(), archive)]);
    operation.set_archive_view_links(Arc::new(Links));
    run(operation, |item| {
        // Known by its place in the archive.
        assert!(item.source.to_string_lossy().contains(ARCHIVE));
        assert!(item.administrator);
        assert_eq!(item.others, names.len() > 1);
        Some(AGREES)
    })
}

#[test]
fn items_of_an_archive_are_copied_as_administrator() {
    let files = album();
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = take(&files, &["album"], &system);
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!((run.asked.len(), system.asked()), (1, 1));
    assert_eq!(content(&files.closed.folder()), content(files.mine.path()));
}

#[test]
fn a_link_of_an_archive_is_created_or_told() {
    let files = Files::new(&["first", "a-link"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = take(&files, &["first", "a-link"], &system);
    if cfg!(unix) {
        assert_eq!(run.operation.status, OpStatus::Completed);
        let link = fs::read_link(files.there("a-link")).unwrap();
        assert_eq!(link, Path::new("first"));
    } else {
        assert_eq!(run.left().archived, [(MemberLeft::Protected, 1)]);
        assert_eq!(files.closed.names(), ["first"]);
    }
}

/// Alone, it is what the user is asked about.
#[cfg(unix)]
#[test]
fn a_link_alone_asks_for_the_administrator_too() {
    let files = Files::new(&["a-link"]);
    let system = System::new(&files.closed, [Ok(Arc::new(Side::new(&files.closed)))]);
    let run = take(&files, &["a-link"], &system);
    assert_eq!(run.operation.status, OpStatus::Completed);
    assert_eq!(files.closed.names(), ["a-link"]);
}
