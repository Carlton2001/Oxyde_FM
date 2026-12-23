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
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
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
    let views = conflicts_from_views(sources.clone(), text(target), &mut check).unwrap();
    let indexes = conflicts_from_indexes(&sources, &text(target));
    assert_eq!(indexes.is_some(), indexed, "{sources:?} {indexes:?}");
    // No archive is decoded for what its index tells.
    let decoded = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = decoded.clone();
    let found = with_hook_for_tests(
        move |stage, _, _| {
            seen.set(seen.get() | (stage == Stage::BrokerBeforeSourceRead));
            Ok(())
        },
        || check(sources, text(target)).unwrap(),
    );
    assert_eq!(decoded.get(), !indexed);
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
            // Windows takes both names for one: the view decides.
            assert_eq!(conflicts(&[case], archive, false).len(), 1);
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
        std::thread::sleep(Duration::from_millis(2_100));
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
        assert_eq!(conflicts(sources, &docs, true).len(), 1);
        // Rewritten in place, with every date restored.
        #[cfg(target_os = "windows")]
        {
            let other = temp.path().join("other.zip");
            super::zip(&other, "docs/set.txt", b"old", false);
            std::thread::sleep(Duration::from_millis(2_100));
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
        std::thread::sleep(Duration::from_millis(2_100));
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
