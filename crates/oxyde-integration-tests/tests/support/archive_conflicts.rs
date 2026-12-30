//! Conflicts told by the archives' indexes, against those a view shows, for each format.
use super::{fixtures, native, operation, rar_sets, test_slots::alone};
use oxyde_archive::systems::archive_operations::{conflicts_from_indexes, conflicts_from_views};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
use oxyde_core::models::{
    error::ArchivePasswordFailure,
    file_entry::{ConflictEntry, FileEntry},
    CommandError,
};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager, OpStatus};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::channel,
    time::{Duration, UNIX_EPOCH},
};

type Conflicts = Result<Vec<ConflictEntry>, CommandError>;

fn check(sources: Vec<String>, target: String) -> Conflicts {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(oxyde_fs::commands::ops::check_conflicts(sources, target))
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Every field the dialog reads.
fn entry(entry: &FileEntry) -> impl PartialEq + std::fmt::Debug {
    (
        entry.name.clone(),
        entry.path.clone(),
        entry.is_dir,
        entry.size,
        entry.modified,
        entry.folders_count,
        entry.files_count,
    )
}

/// The conflicts of a transfer as asked before queuing, checked equal to the view's;
/// `indexed` tells whether the indexes alone must have told them.
#[track_caller]
fn conflicts(sources: &[PathBuf], target: &Path, indexed: bool) -> Vec<ConflictEntry> {
    let sources: Vec<_> = sources.iter().map(|path| text(path)).collect();
    let views = conflicts_from_views(
        &operation(FileOpType::Copy),
        sources.clone(),
        text(target),
        &mut check,
    )
    .unwrap();
    let indexes = conflicts_from_indexes(&operation(FileOpType::Copy), &sources, &text(target));
    assert_eq!(indexes.is_some(), indexed, "{sources:?} {indexes:?}");
    // No archive is decoded for what its index tells.
    let (found, read) = reads(|| check(sources, text(target)).unwrap());
    assert_eq!(read.view, !indexed);
    assert_eq!(found.len(), views.len(), "{found:?} {views:?}");
    for (found, view) in found.iter().zip(&views) {
        assert_eq!(found.name, view.name);
        for (found, view) in [(&found.source, &view.source), (&found.target, &view.target)] {
            let mut found = found.clone();
            // What has no date in the archive takes that of each view's extraction.
            if !indexed {
                found.modified = view.modified;
            }
            assert_eq!(format!("{:?}", entry(&found)), format!("{:?}", entry(view)));
        }
    }
    found
}

/// What a check read of its archives.
#[derive(Debug, Default, PartialEq, Eq)]
struct Reads {
    /// An index, by a worker.
    index: bool,
    /// Every member, decoded into a view.
    view: bool,
}

fn reads<T>(run: impl FnOnce() -> T) -> (T, Reads) {
    let stages = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = stages.clone();
    let result = with_hook_for_tests(
        move |stage, _, _| {
            seen.borrow_mut().push(stage);
            Ok(())
        },
        run,
    );
    let stages = stages.borrow();
    let read = Reads {
        index: stages.contains(&Stage::BeforeIndexWorker),
        view: stages.contains(&Stage::BrokerBeforeSourceRead),
    };
    (result, read)
}

/// Past the step of a file system's clock, before which no index is kept.
fn settle() {
    std::thread::sleep(Duration::from_millis(2_100));
}

/// The formats Oxyde writes, holding one file dated to the millisecond.
fn written(root: &Path) -> Vec<PathBuf> {
    let source = root.join("written");
    fs::create_dir(&source).unwrap();
    let file = source.join("dated.txt");
    fs::write(&file, b"dated").unwrap();
    let date = UNIX_EPOCH + Duration::from_millis(1_623_752_431_987);
    let options = fs::File::options().write(true).open(&file).unwrap();
    options.set_modified(date).unwrap();
    drop(options);
    ["zip", "tar", "tar.zst", "7z"]
        .into_iter()
        .map(|extension| {
            let archive = root.join(format!("written.{extension}"));
            FileOperationManager::perform_compress(
                &operation(FileOpType::Compress),
                vec![file.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            archive.join("dated.txt")
        })
        .collect()
}

fn rar(root: &Path) -> PathBuf {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    let date = rars::Timestamp::from_unix_nanoseconds(1_623_752_431_987_654_300);
    builder
        .add_bytes(b"docs/a.txt".to_vec(), b"rar".to_vec(), date, None)
        .unwrap();
    let archive = root.join("dated.rar");
    fs::write(&archive, builder.to_bytes().unwrap()).unwrap();
    archive.join("docs").join("a.txt")
}

#[test]
fn a_copy_out_of_each_format_shows_the_conflicts_of_a_view() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let mut members: Vec<_> = fixtures(temp.path())
            .into_iter()
            .map(|(archive, name, _)| {
                archive.join(name.replace('/', std::path::MAIN_SEPARATOR_STR))
            })
            .collect();
        members.extend(written(temp.path()));
        members.push(rar(temp.path()));
        settle();
        for (index, member) in members.iter().enumerate() {
            let archive = member
                .ancestors()
                .find(|path| path.is_file())
                .unwrap()
                .to_path_buf();
            let target = temp.path().join(format!("target-{index}"));
            fs::create_dir(&target).unwrap();
            let sources = std::slice::from_ref(member);
            assert!(conflicts(sources, &target, true).is_empty());

            // The index of a 7z or an ISO has no date to show.
            let extension = archive.extension().unwrap().to_str().unwrap();
            let dated = !["7z", "iso"].contains(&extension);
            let taken = target.join(member.file_name().unwrap());
            fs::write(&taken, b"already here").unwrap();
            let found = conflicts(sources, &target, dated);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].source.path, text(member));
            assert_eq!(found[0].target.path, text(&taken));

            // The rest does not depend on how a TAR is compressed.
            if !["zip", "7z", "rar", "tar"].contains(&extension) {
                continue;
            }
            // A folder in the way of a file is no merge.
            fs::remove_file(&taken).unwrap();
            fs::create_dir(&taken).unwrap();
            assert_eq!(conflicts(sources, &target, dated).len(), 1);

            // A folder to merge is compared in a view, a free one is not.
            let folder = member.parent().unwrap().to_path_buf();
            if folder != archive {
                let merged = target.join(folder.file_name().unwrap());
                let sources = std::slice::from_ref(&folder);
                assert!(conflicts(sources, &target, true).is_empty());
                fs::create_dir(&merged).unwrap();
                fs::write(merged.join(member.file_name().unwrap()), b"here").unwrap();
                assert_eq!(conflicts(sources, &target, false).len(), 2);
            }
        }
    });
}

#[test]
fn a_copy_into_an_archive_shows_the_conflicts_of_a_view() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let members = written(temp.path());
        settle();
        for member in &members {
            let archive = member.parent().unwrap();
            let folder = temp.path().join("from");
            let _ = fs::create_dir(&folder);
            let (same, other, case) = (
                folder.join("dated.txt"),
                folder.join("other.txt"),
                folder.join("upper").join("DATED.TXT"),
            );
            fs::create_dir_all(case.parent().unwrap()).unwrap();
            for path in [&same, &other, &case] {
                fs::write(path, b"new content").unwrap();
            }
            let dated = archive.extension().unwrap() != "7z";
            assert!(conflicts(std::slice::from_ref(&other), archive, true).is_empty());
            let found = conflicts(&[other, same.clone()], archive, dated);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].source.path, text(&same));
            assert_eq!(found[0].target.path, text(member));
            // Windows takes both names for one, Linux does not: the view decides.
            let same_name = usize::from(cfg!(target_os = "windows"));
            assert_eq!(conflicts(&[case], archive, false).len(), same_name);
            // Onto itself, a member is no conflict; a folder never copied has none.
            assert!(conflicts(std::slice::from_ref(member), archive, true).is_empty());
            assert!(conflicts(&[folder], archive, true).is_empty());
        }
        // From an archive to another.
        let found = conflicts(&members[..1], members[1].parent().unwrap(), true);
        assert_eq!(found.len(), 1);
    });
}

#[test]
fn a_refused_password_is_still_asked_before_queuing() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        let archive = temp.path().join("secret.zip");
        // Names in clear: the listing alone asks nothing.
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .with_aes_encryption(zip::AesMode::Aes256, "right");
        writer.start_file("note.txt", options).unwrap();
        std::io::Write::write_all(&mut writer, b"secret").unwrap();
        writer.finish().unwrap();
        let sets = rar_sets::rar_set(temp.path(), Some("right"), false);
        settle();
        for (archive, name, indexed) in [
            (&archive, "note.txt", true),
            // Only decoding proves the password of a split RAR.
            (&sets[0], "last.txt", false),
        ] {
            let source = archive.join(name);
            let refusal = || {
                let error = check(vec![text(&source)], text(&target)).unwrap_err();
                ArchivePasswordFailure::from_message(&error.to_string())
            };
            forget(archive);
            assert_eq!(refusal(), Some(ArchivePasswordFailure::Required));
            remember(archive, ArchiveSecret::new("wrong".into()).unwrap());
            assert_eq!(refusal(), Some(ArchivePasswordFailure::Wrong));
            remember(archive, ArchiveSecret::new("right".into()).unwrap());
            assert!(conflicts(&[source], &target, indexed).is_empty());
            forget(archive);
        }
    });
}

#[test]
fn the_check_before_running_sees_the_archive_as_it_is() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("source.zip");
        super::zip(&archive, "docs/old.txt", b"old", false);
        let added = temp.path().join("new.txt");
        fs::write(&added, b"added").unwrap();
        let docs = archive.join("docs");
        settle();
        let sources = std::slice::from_ref(&added);
        assert!(conflicts(sources, &docs, true).is_empty());
        // Replaced while the operation waited, by an archive of the same date.
        let date = fs::metadata(&archive).unwrap().modified().unwrap();
        super::zip(&archive, "docs/new.txt", b"old", false);
        fs::File::options()
            .write(true)
            .open(&archive)
            .unwrap()
            .set_modified(date)
            .unwrap();
        // Too recent for its index to be kept, too small to read it for this check alone.
        assert_eq!(conflicts(sources, &docs, false).len(), 1);
        // Rewritten in place, with every date restored.
        #[cfg(target_os = "windows")]
        {
            let other = temp.path().join("other.zip");
            super::zip(&other, "docs/set.txt", b"old", false);
            settle();
            assert_eq!(conflicts(sources, &docs, true).len(), 1);
            super::archive_index::rewrite_under_its_dates(&archive, &fs::read(&other).unwrap());
            assert!(conflicts(sources, &docs, true).is_empty());
        }
        // A member that left the archive is an error, as in a view.
        let gone = docs.join("old.txt");
        fs::write(temp.path().join("old.txt"), b"here").unwrap();
        assert!(check(vec![text(&gone)], text(temp.path())).is_err());
    });
}

#[test]
fn a_check_reads_an_index_only_where_it_spares_a_view() {
    const INDEX: Reads = Reads {
        index: true,
        view: false,
    };
    const VIEW: Reads = Reads {
        index: false,
        view: true,
    };
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archives: Vec<_> = fixtures(temp.path())
            .into_iter()
            .map(|(archive, _, _)| archive)
            .collect();
        let archive = |extension: &str| {
            archives
                .iter()
                .find(|path| text(path).ends_with(extension))
                .unwrap()
                .clone()
        };
        let target = |name: &str| {
            let target = temp.path().join(name);
            fs::create_dir(&target).unwrap();
            target
        };
        let read = |source: PathBuf, target: &Path| {
            let (found, read) = reads(|| check(vec![text(&source)], text(target)).unwrap());
            (found.len(), read)
        };
        let (free, folder, file) = (target("free"), target("folder"), target("file"));
        fs::create_dir(folder.join("docs")).unwrap();
        let name = "école.txt";
        fs::write(file.join(name), b"here").unwrap();

        // Changed just now, an index could not be kept: a view costs less, unless the
        // archive is large.
        let docs = archive("source.zip").join("docs");
        assert_eq!(read(docs.clone(), &free), (0, VIEW));
        let large = temp.path().join("large.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&large).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer.start_file("large.bin", options).unwrap();
        io::Write::write_all(&mut writer, &vec![7; 32 * 1024 * 1024]).unwrap();
        writer.finish().unwrap();
        assert_eq!(read(large.join("large.bin"), &free), (0, INDEX));

        settle();
        // A folder to merge, or a taken name in a format without dates, needs the view.
        let compressed = archive("source.tar.xz").join("docs");
        assert_eq!(read(compressed.clone(), &folder), (1, VIEW));
        assert_eq!(
            read(archive("source.7z").join("docs").join(name), &file),
            (1, VIEW)
        );
        // Kept, it is read once for every check that follows.
        assert_eq!(read(compressed.clone(), &free), (0, INDEX));
        assert_eq!(read(compressed.clone(), &free), (0, Reads::default()));
        assert_eq!(read(compressed.join(name), &file), (1, Reads::default()));
        assert_eq!(read(compressed, &folder), (1, VIEW));
        assert_eq!(read(docs, &free), (0, INDEX));
    });
}

#[test]
fn a_damaged_member_is_reported_by_the_transfer_which_does_not_publish_it() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        let archive = temp.path().join("damaged.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for name in ["good.txt", "bad.txt"] {
            writer.start_file(name, options).unwrap();
            io::Write::write_all(&mut writer, b"content").unwrap();
        }
        writer.finish().unwrap();
        // The directory stays right, the last member's content no longer matches it.
        let mut bytes = fs::read(&archive).unwrap();
        let last = bytes.windows(7).rposition(|part| part == b"content");
        bytes[last.unwrap()] = b'C';
        fs::write(&archive, &bytes).unwrap();
        settle();
        for kind in [FileOpType::Copy, FileOpType::Move] {
            let moving = kind == FileOpType::Move;
            let transfer = |name: &str| {
                let source = archive.join(name);
                assert!(check(vec![text(&source)], text(&target))
                    .unwrap()
                    .is_empty());
                let (operation, target) = (operation(kind.clone()), Some(target.clone()));
                let sources = vec![source];
                FileOperationManager::perform_copy(&operation, sources, target, moving, None)
            };
            transfer("bad.txt").unwrap_err();
            assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
            assert_eq!(fs::read(&archive).unwrap(), bytes);
            // The other one goes out, but an archive that keeps a damaged member is not rebuilt.
            assert_eq!(transfer("good.txt").is_err(), moving);
            assert_eq!(fs::read(&archive).unwrap(), bytes);
            let copied = fs::read(target.join("good.txt")).ok();
            assert_eq!(copied, (!moving).then(|| b"content".to_vec()));
            let _ = fs::remove_file(target.join("good.txt"));
        }
    });
}

/// Runs `action` while `request` holds the slot of its worker, as a long search does; false
/// when `action` ended only because the slot was given up.
fn while_held(
    request: impl FnOnce(&dyn Fn() -> io::Result<()>) + Send,
    action: impl FnOnce(),
) -> bool {
    std::thread::scope(|scope| {
        let (hold, held) = channel();
        let (release, released) = channel::<()>();
        let holder = scope.spawn(move || {
            let calls = std::cell::Cell::new(0);
            let in_time = std::cell::Cell::new(false);
            native(|| {
                request(&|| {
                    calls.set(calls.get() + 1);
                    // Asked before the request, before its slot, then once it holds it.
                    if calls.get() < 3 {
                        return Ok(());
                    }
                    hold.send(()).unwrap();
                    in_time.set(released.recv_timeout(Duration::from_secs(30)).is_ok());
                    Err(io::Error::new(io::ErrorKind::Interrupted, "released"))
                })
            });
            in_time.get()
        });
        held.recv_timeout(Duration::from_secs(60))
            .expect("the request must take its slot");
        action();
        let _ = release.send(());
        holder.join().unwrap()
    })
}

#[test]
fn a_check_does_not_wait_for_a_search_or_a_listing_under_way() {
    let _slot = alone();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (archive, other) = (
            temp.path().join("source.zip"),
            temp.path().join("other.zip"),
        );
        for path in [&archive, &other] {
            super::zip(path, "docs/old.txt", b"old", false);
        }
        let added = temp.path().join("docs");
        fs::write(&added, b"added").unwrap();
        settle();
        let found = || check(vec![text(&added)], text(&archive)).unwrap().len();
        // The index is not kept yet: the check reads it where a search does.
        assert!(while_held(
            |checkpoint| {
                oxyde_archive::commands::archive::index_archive_contents(&other, checkpoint)
                    .unwrap_err();
            },
            || assert_eq!(found(), 1),
        ));
        // Once kept, only the password is checked, where the folders are listed.
        oxyde_archive::commands::archive::list_archive_contents(text(&archive), String::new())
            .unwrap();
        assert!(while_held(
            |checkpoint| {
                oxyde_archive::commands::archive::list_archive_contents_checked(
                    text(&other),
                    String::new(),
                    checkpoint,
                )
                .unwrap_err();
            },
            || assert_eq!(found(), 1),
        ));
    });
}

/// A folder to merge, so that only a view tells its conflicts: what the user does while it is
/// decoded, on the operation shown for it, then what is found and how often it was read.
fn looked_for(
    act: impl Fn(&FileOperationManager, &str) + 'static,
) -> (Result<Option<Vec<ConflictEntry>>, CommandError>, usize) {
    let temp = tempfile::tempdir().unwrap();
    let (archive, target) = (temp.path().join("source.zip"), temp.path().join("target"));
    super::zip(&archive, "docs/old.txt", &vec![7; 4 << 20], false);
    fs::create_dir_all(target.join("docs")).unwrap();
    fs::write(target.join("docs/old.txt"), b"here").unwrap();
    let manager = std::sync::Arc::new(FileOperationManager::new());
    let (seen, reads) = (manager.clone(), std::rc::Rc::new(std::cell::Cell::new(0)));
    let counted = reads.clone();
    let transfer = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    let found = with_hook_for_tests(
        move |stage, _, _| {
            if stage == Stage::BrokerBeforeSourceRead {
                if counted.get() == 0 {
                    let shown = seen.list_summaries();
                    assert_eq!(shown.len(), 1);
                    assert_eq!(shown[0].progress.status, OpStatus::Calculating);
                    act(&seen, &shown[0].progress.id);
                }
                counted.set(counted.get() + 1);
            }
            Ok(())
        },
        || {
            let sources = vec![text(&archive.join("docs"))];
            manager.look_for_conflicts(transfer, sources, text(&target))
        },
    );
    assert!(manager.list_summaries().is_empty());
    (found, reads.get())
}

#[test]
fn a_check_shows_as_an_operation_that_stops_and_pauses() {
    let _slot = alone();
    native(|| {
        let (found, whole) = looked_for(|_, _| {});
        assert_eq!(found.unwrap().unwrap().len(), 2);
        let (found, read) = looked_for(|manager, id| assert!(manager.cancel_operation(id)));
        assert!(found.unwrap().is_none());
        assert!(read < whole, "{read} {whole}");
        let (found, _) = looked_for(|manager, id| {
            assert!(manager.set_paused(id, true));
            assert_eq!(manager.operation_state(id).unwrap().1, OpStatus::Paused);
            assert!(manager.set_paused(id, false));
            assert_eq!(
                manager.operation_state(id).unwrap().1,
                OpStatus::Calculating
            );
        });
        assert_eq!(found.unwrap().unwrap().len(), 2);
    });
}
