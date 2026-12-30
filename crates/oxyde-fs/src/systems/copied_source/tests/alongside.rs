use super::*;
use crate::systems::copy_hash;
use crate::systems::copy_stages::{CopyStages, Scope};
use crate::systems::source_reading::{Compare, Reading};
use std::os::unix::fs::FileExt;
use std::sync::Arc;

/// Holds the source and reads it beside a copy of the same content, as a move does.
fn read_beside(path: &std::path::Path) -> CopiedSource {
    let mut held = CopiedSource::open(path).unwrap();
    let output = tempfile::NamedTempFile::new().unwrap();
    std::fs::copy(path, output.path()).unwrap();
    let reading = Reading::start(Some(held.file()), Compare::Move)
        .unwrap()
        .unwrap();
    let length = output.as_file().metadata().unwrap().len();
    let beside = reading.beside(length);
    let written =
        copy_hash::hash_beside(output.as_file(), beside.as_ref(), &mut || Ok(())).unwrap();
    let read = reading
        .compare(output.as_file(), &written, &mut || Ok(()))
        .unwrap();
    held.read_beside_copy(read);
    held
}

#[test]
fn a_source_read_beside_its_copy_is_not_read_again_before_removal() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source");
    std::fs::write(&path, vec![3u8; 300_000]).unwrap();
    let expected = blake3::hash(&[3u8; 300_000]).to_hex().to_string();
    let stages = Arc::new(CopyStages::default());
    let _scope = Scope::enter(Some(stages.clone()));
    let mut held = read_beside(&path);
    assert_eq!(stages.verified(), 600_000);
    held.verify(&expected, &mut || Ok(())).unwrap();
    assert_eq!(stages.verified(), 600_000);
    held.remove_verified(&mut || Ok(())).unwrap();
    assert!(!path.exists());
}

#[test]
fn a_source_written_after_its_read_beside_the_copy_is_read_again() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source");
    std::fs::write(&path, b"original").unwrap();
    let expected = blake3::hash(b"original").to_hex().to_string();
    let mut held = read_beside(&path);
    // Same length and content size: only the change time tells the write apart.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .write_all_at(b"changed!", 0)
        .unwrap();
    assert!(held.verify(&expected, &mut || Ok(())).is_err());
    assert!(path.exists());
}

#[test]
fn a_source_whose_copy_left_its_name_during_a_pause_is_not_removed() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    std::fs::write(&source, b"only content").unwrap();
    for replaced in [false, true] {
        let mut held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        let mut paused = || {
            let _ = std::fs::remove_file(&destination);
            if replaced {
                std::fs::write(&destination, b"another file")?;
            }
            Ok(())
        };
        let error = held.remove_copied(&output, &mut paused).unwrap_err();
        assert_eq!(error.to_string(), MOVED_COPY_GONE);
        assert_eq!(std::fs::read(&source).unwrap(), b"only content");
    }
}

/// A source copied for a move, and its copy.
fn copied(folder: &std::path::Path) -> (CopiedSource, CopiedFile) {
    let (source, destination) = (folder.join("source"), folder.join("destination"));
    std::fs::write(&source, b"original").unwrap();
    let _ = std::fs::remove_file(&destination);
    let held = CopiedSource::open(&source).unwrap();
    let file = Some(held.file());
    let output =
        super::super::file_copy::copy_with_source(&source, &destination, false, file, &mut |_| {
            Ok(())
        });
    (held, output.unwrap())
}

/// Many programs save so, and the copy does not have it.
#[test]
fn a_source_saved_in_place_as_its_archive_is_checked_is_not_removed() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let save = || std::fs::write(&source, b"new version, longer");
    for paused in [false, true] {
        let (mut held, output) = copied(root.path());
        let mut pause = || if paused { save() } else { Ok(()) };
        let mut published = || {
            save()?;
            Ok(true)
        };
        let error = held.remove_published(&output, &mut pause, &mut published);
        let error = error.unwrap_err().to_string();
        assert!(error.contains(MOVED_SOURCE_CHANGED), "{paused}: {error}");
        assert_eq!(std::fs::read(&source).unwrap(), b"new version, longer");
        assert_eq!(std::fs::read(&output.path).unwrap(), b"original");
    }
}

#[test]
fn a_source_saved_in_place_during_a_pause_is_not_given_to_an_administrator() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let (mut held, output) = copied(root.path());
    let expected = blake3::hash(b"original").to_hex().to_string();
    held.verify(&expected, &mut || Ok(())).unwrap();
    let mut pause = || std::fs::write(&source, b"new version, longer");
    let released = held.release(&output, &mut pause);
    assert!(released.is_err());
    assert_eq!(std::fs::read(&source).unwrap(), b"new version, longer");
}

#[test]
fn a_source_only_touched_as_its_archive_is_checked_is_read_again() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let date = std::time::SystemTime::UNIX_EPOCH;
    for always in [false, true] {
        let (mut held, output) = copied(root.path());
        let mut asked = 0;
        let mut published = || {
            asked += 1;
            if always || asked == 1 {
                let date = date + std::time::Duration::from_secs(asked);
                std::fs::File::open(&source)?.set_modified(date)?;
            }
            Ok(true)
        };
        let removed = held.remove_published(&output, &mut || Ok(()), &mut published);
        assert_eq!((removed.is_ok(), source.exists()), (!always, always));
        assert_eq!(asked, if always { 3 } else { 2 });
    }
}
