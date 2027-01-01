use super::*;
use crate::utils::archive_password;
use std::fs;

fn member(archive: &Path, relative: &str, size: u64) -> FileEntry {
    let relative = relative.replace('/', std::path::MAIN_SEPARATOR_STR);
    FileEntry {
        archive_path: Some(Arc::new(archive.to_path_buf())),
        name: relative.rsplit(MAIN_SEPARATOR).next().unwrap().to_owned(),
        path: archive.join(&relative).to_string_lossy().into_owned(),
        size,
        modified: 34,
        ..FileEntry::default()
    }
}

fn entries(archive: &Path) -> Vec<FileEntry> {
    let mut folder = member(archive, "docs", 0);
    folder.is_dir = true;
    let mut hidden = member(archive, "docs/école.txt", 3);
    hidden.is_hidden = true;
    let mut system = member(archive, "docs2/deep/er.txt", 5);
    system.is_system = true;
    vec![hidden, folder, system, member(archive, "root.txt", 7)]
}

fn kept(archive: &Path, count: usize) -> Kept {
    let entries: Vec<_> = (0..count)
        .map(|index| member(archive, &format!("{index}"), 1))
        .collect();
    Kept {
        archive: archive.to_path_buf(),
        stamp: Stamp::of(archive).unwrap(),
        secret: None,
        index: Index::new(archive, &entries).unwrap(),
        checked: OnceLock::new(),
    }
}

/// Keeps `entries` for `archive`, whose last change is too recent to be kept otherwise.
fn keep_now(archive: &Path, secret: Option<&ArchiveSecret>, entries: &[FileEntry]) {
    let (stamp, files) = Stamp::open(archive).unwrap();
    Reading {
        archive: archive.to_path_buf(),
        secret: secret.cloned(),
        stamp,
        files,
    }
    .keep(entries);
}

fn same(left: &[FileEntry], right: &[FileEntry]) {
    // `FileEntry` compares nothing itself: its text shows every field.
    assert_eq!(format!("{left:?}"), format!("{right:?}"));
}

fn secret(text: &str) -> ArchiveSecret {
    ArchiveSecret::new(text.into()).unwrap()
}

#[test]
fn a_kept_index_gives_back_the_folders_and_the_tree_of_the_worker() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    let all = entries(&archive);
    assert!(folder(&archive, "", None).is_none());
    keep_now(&archive, None, &all);
    same(&whole(&archive, None).unwrap(), &all);
    let sizes = |selected: Option<&str>| super::sizes(&archive, None, selected.map(Path::new));
    assert_eq!(sizes(None), Some(vec![3, 5, 7]), "not the folder");
    assert_eq!(sizes(Some("docs2/deep/er.txt")), Some(vec![5]));
    assert_eq!(sizes(Some("er.txt")), Some(vec![]));
    for internal in ["", "docs", "docs2", "docs2/deep"] {
        same(
            &folder(&archive, internal, None).unwrap().unwrap(),
            &directory_entries(&archive, internal, &all).unwrap(),
        );
    }
    // An absent folder is the worker's error, not an empty listing.
    let error = folder(&archive, "doc", None).unwrap().unwrap_err();
    assert_eq!(
        error.to_string(),
        directory_entries(&archive, "doc", &all)
            .unwrap_err()
            .to_string()
    );
    forget(&archive);
    assert!(whole(&archive, None).is_none());
}

#[test]
fn only_an_ordinary_file_that_nothing_disputes_is_decoded_alone() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    let file = |name: &str| ordinary_file(&archive, None, Path::new(name));
    assert!(file("root.txt").is_none(), "without an index");
    let mut all = entries(&archive);
    let mut link = member(&archive, "link", 4);
    link.is_symlink = true;
    let mut hard = member(&archive, "hard", 4);
    hard.archive_member = Some(Box::new(ArchiveMember::HardLink("link".into())));
    let taken = ["a", "a/b", "twice", "twice"].map(|name| member(&archive, name, 1));
    all.extend([link, hard].into_iter().chain(taken));
    keep_now(&archive, None, &all);
    let found = file("docs2/deep/er.txt").unwrap();
    let OrdinaryFile {
        size,
        before,
        others,
        other_bytes,
    } = found;
    assert_eq!((size, before, others, other_bytes), (5, 3, 9, 22));
    let text = |name: &str| name.replace('/', std::path::MAIN_SEPARATOR_STR);
    for name in ["docs/école.txt", "root.txt"] {
        assert!(file(&text(name)).is_some(), "{name}");
    }
    for name in [
        "docs", "docs2", "link", "hard", "a", "a/b", "twice", "absent", "",
    ] {
        assert!(file(&text(name)).is_none(), "{name}");
    }
    assert!(file("ROOT.txt").is_none(), "another name");
    forget(&archive);
}

/// A compressed TAR is read twice for one file: with few others to spare, that is longer.
#[test]
fn a_large_file_far_in_a_compressed_tar_is_not_decoded_alone() {
    const MIB: u64 = 1024 * 1024;
    let file = |size, before, others| OrdinaryFile {
        size,
        before,
        others,
        other_bytes: before,
    };
    let (few, many) = (file(MIB, 100 * MIB, 4), file(MIB, 100 * MIB, 20_000));
    for format in [ArchiveFormat::TarGz, ArchiveFormat::TarXz] {
        assert!(!few.is_less_alone(format) && many.is_less_alone(format));
        assert!(file(3_000, 0, 1).is_less_alone(format), "the first one");
    }
    for format in [ArchiveFormat::Zip, ArchiveFormat::SevenZip] {
        assert!(few.is_less_alone(format));
    }
    assert!(few.is_less_alone(ArchiveFormat::Tar));
    assert!(!file(100 * MIB, MIB, 4).is_less_alone(ArchiveFormat::Tar));
}

#[test]
fn a_changed_or_replaced_archive_is_read_again() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    let other = temp.path().join("other.zip");
    let changes: [(&str, &dyn Fn()); 4] = [
        ("rewritten with its size and date", &|| {
            let date = fs::metadata(&archive).unwrap().modified().unwrap();
            fs::write(&archive, b"CONTENT").unwrap();
            fs::File::options()
                .write(true)
                .open(&archive)
                .unwrap()
                .set_modified(date)
                .unwrap();
        }),
        ("replaced with the same content, size and date", &|| {
            let date = fs::metadata(&archive).unwrap().modified().unwrap();
            fs::write(&other, b"content").unwrap();
            fs::File::options()
                .write(true)
                .open(&other)
                .unwrap()
                .set_modified(date)
                .unwrap();
            fs::rename(&other, &archive).unwrap();
        }),
        ("grown", &|| fs::write(&archive, b"longer content").unwrap()),
        ("removed", &|| fs::remove_file(&archive).unwrap()),
    ];
    for (name, change) in changes {
        fs::write(&archive, b"content").unwrap();
        keep_now(&archive, None, &entries(&archive));
        assert!(whole(&archive, None).is_some(), "{name}");
        // Past the clock's own step, which `settled` waits for before a first reading.
        std::thread::sleep(Duration::from_millis(50));
        change();
        assert!(whole(&archive, None).is_none(), "{name}");
        // The doubt dropped it for good.
        assert!(store().of(&archive).is_none(), "{name}");
    }
}

#[test]
fn an_archive_changed_too_recently_or_during_its_reading_is_not_kept() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    assert!(Reading::begin(&archive, None).is_none());
    assert!(Reading::begin(&temp.path().join("absent.zip"), None).is_none());

    let (stamp, files) = Stamp::open(&archive).unwrap();
    drop(files);
    std::thread::sleep(Duration::from_millis(50));
    fs::write(&archive, b"changed").unwrap();
    Reading {
        archive: archive.clone(),
        secret: None,
        stamp,
        files: Vec::new(),
    }
    .keep(&entries(&archive));
    assert!(store().of(&archive).is_none());
}

#[test]
fn a_split_rar_is_read_again_when_any_volume_changes_appears_or_leaves() {
    let temp = tempfile::tempdir().unwrap();
    let volume = |index: usize| temp.path().join(format!("film.part{index}.rar"));
    for index in 1..=2 {
        fs::write(volume(index), b"volume").unwrap();
    }
    let archive = volume(1);
    let changes: [&dyn Fn(); 3] = [
        &|| fs::write(volume(2), b"VOLUME").unwrap(),
        &|| fs::write(volume(3), b"volume").unwrap(),
        &|| fs::remove_file(volume(3)).unwrap(),
    ];
    for change in changes {
        keep_now(&archive, None, &entries(&archive));
        assert!(whole(&archive, None).is_some());
        std::thread::sleep(Duration::from_millis(50));
        change();
        assert!(whole(&archive, None).is_none());
    }
}

#[test]
fn an_index_is_served_only_for_the_remembered_password_it_was_read_with() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.7z");
    fs::write(&archive, b"content").unwrap();
    let (first, second) = (secret("first"), secret("second"));
    archive_password::remember(&archive, first.clone());
    keep_now(&archive, Some(&first), &entries(&archive));
    assert!(whole(&archive, Some(&first)).is_some());
    assert!(whole(&archive, Some(&second)).is_none());
    assert!(whole(&archive, Some(&first)).is_none(), "dropped for good");

    // Changing or forgetting the password frees the names at once.
    keep_now(&archive, Some(&first), &entries(&archive));
    archive_password::remember(&archive, second.clone());
    assert!(store().of(&archive).is_none());
    keep_now(&archive, Some(&second), &entries(&archive));
    assert!(store().of(&archive).is_some());
    archive_password::forget(&archive);
    assert!(store().of(&archive).is_none());

    // A reading that ends after the password was forgotten keeps nothing.
    keep_now(&archive, Some(&second), &entries(&archive));
    assert!(store().of(&archive).is_none());
}

#[test]
fn a_folder_is_listed_alike_whatever_the_order_of_its_members() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    let names = ["a/b/1", "a/b", "a", "ab", "a/2", "a/b/3", "b/1", "b", "a/2"];
    for turn in 0..names.len() {
        let mut all: Vec<_> = names
            .iter()
            .zip(1..)
            .map(|(name, size)| member(&archive, name, size))
            .collect();
        for folder in [1, 2] {
            all[folder].is_dir = true;
        }
        all.rotate_left(turn);
        for all in [all.clone(), all.into_iter().rev().collect()] {
            keep_now(&archive, None, &all);
            for internal in ["", "a", "a/b", "b"] {
                same(
                    &folder(&archive, internal, None).unwrap().unwrap(),
                    &directory_entries(&archive, internal, &all).unwrap(),
                );
            }
        }
    }
}

#[test]
fn a_password_is_checked_once_for_an_index() {
    use crate::models::error::ArchivePasswordFailure::{self, Required, Wrong};
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    let asked = std::cell::Cell::new(0);
    let ask = |secret: Option<&ArchiveSecret>, answer: Option<ArchivePasswordFailure>| {
        let result = checked(&archive, secret, || {
            asked.set(asked.get() + 1);
            answer.map_or(Ok(()), |failure| Err(failure.into()))
        });
        let refusal = result.map_err(|error| error.to_string()).err();
        let refusal = refusal.map(|it| ArchivePasswordFailure::from_message(&it).unwrap());
        (refusal, asked.replace(0))
    };
    // Nothing tells later whether the archive changed.
    assert_eq!(ask(None, Some(Required)), (Some(Required), 1));
    assert_eq!(ask(None, Some(Required)), (Some(Required), 1));
    keep_now(&archive, None, &entries(&archive));
    assert_eq!(ask(None, Some(Required)), (Some(Required), 1));
    assert_eq!(ask(None, None), (Some(Required), 0));
    // The password the user gives is always checked.
    let right = secret("right");
    assert_eq!(ask(Some(&right), None), (None, 1));
    archive_password::remember(&archive, right.clone());
    keep_now(&archive, Some(&right), &entries(&archive));
    assert_eq!(ask(Some(&right), Some(Wrong)), (Some(Wrong), 1));
    assert_eq!(ask(Some(&right), None), (None, 1), "a refusal is not kept");
    assert_eq!(ask(Some(&right), Some(Wrong)), (None, 0));
    fs::write(&archive, b"changed content").unwrap();
    assert_eq!(ask(Some(&right), Some(Wrong)), (Some(Wrong), 1));
    archive_password::forget(&archive);
}

#[test]
fn the_least_recently_used_indexes_leave_first_and_a_large_one_is_never_kept() {
    let temp = tempfile::tempdir().unwrap();
    let archives: Vec<_> = (0..4)
        .map(|index| {
            let path = temp.path().join(format!("{index}.zip"));
            fs::write(&path, b"content").unwrap();
            path
        })
        .collect();
    let mut store = Store::new(Limits {
        bytes: usize::MAX,
        entries: 5,
        idle: Duration::from_secs(60),
    });
    store.add(kept(&archives[0], 2));
    store.add(kept(&archives[1], 2));
    let first = store.of(&archives[0]).unwrap();
    assert!(store.touch(&first));
    store.add(kept(&archives[2], 2));
    assert!(store.of(&archives[1]).is_none());
    assert!(store.of(&archives[0]).is_some() && store.of(&archives[2]).is_some());
    store.add(kept(&archives[3], 6));
    assert!(store.of(&archives[3]).is_none());
    assert_eq!(store.kept.len(), 2);

    // A new index replaces the previous one of its archive, then the bytes count too.
    store.add(kept(&archives[0], 3));
    assert_eq!(store.kept.len(), 2);
    assert!(!store.touch(&first));
    store.limits.bytes = store.totals().0;
    store.add(kept(&archives[1], 1));
    assert!(store.of(&archives[2]).is_none());
    assert!(store.totals().0 <= store.limits.bytes);
}

#[test]
fn an_unused_index_is_released_after_its_delay() {
    let temp = tempfile::tempdir().unwrap();
    let path = |index: usize| {
        let path = temp.path().join(format!("{index}.zip"));
        fs::write(&path, b"content").unwrap();
        path
    };
    let mut store = Store::new(Limits {
        idle: Duration::from_secs(60),
        ..LIMITS
    });
    store.add(kept(&path(0), 1));
    store.add(kept(&path(1), 1));
    let now = Instant::now();
    store.kept[0].1 = now;
    store.kept[1].1 = now + Duration::from_secs(20);
    assert_eq!(store.release(now), Some(Duration::from_secs(60)));
    assert_eq!(
        store.release(now + Duration::from_secs(60)),
        Some(Duration::from_secs(20))
    );
    assert_eq!(store.kept.len(), 1);
    assert_eq!(store.release(now + Duration::from_secs(80)), None);
    assert!(store.kept.is_empty());
}

#[test]
fn concurrent_requests_changes_and_passwords_never_block_each_other() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("source.zip");
    fs::write(&archive, b"content").unwrap();
    let all = entries(&archive);
    let (sender, done) = std::sync::mpsc::channel();
    for worker in 0..8 {
        let (archive, all, sender) = (archive.clone(), all.clone(), sender.clone());
        std::thread::spawn(move || {
            for round in 0..40 {
                let secret = archive_password::for_archive(&archive);
                if let Some(found) = whole(&archive, secret.as_ref()) {
                    assert_eq!(found.len(), all.len());
                }
                match (worker + round) % 8 {
                    0 => archive_password::remember(&archive, super::tests::secret("shared")),
                    1 => archive_password::forget(&archive),
                    2 => forget(&archive),
                    _ => keep_now(&archive, secret.as_ref(), &all),
                }
            }
            sender.send(()).unwrap();
        });
    }
    for _ in 0..8 {
        done.recv_timeout(Duration::from_secs(60))
            .expect("requests must not deadlock");
    }
    archive_password::forget(&archive);
}
