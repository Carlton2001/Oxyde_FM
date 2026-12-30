use super::super::super::windows_process_launch::native_probe;
use super::*;

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        release_from(self.path());
    }
}

/// A private copy of the probe, so that no other test shares its slot.
fn source(folder: &Path) -> PathBuf {
    let source = folder.join("probe.exe");
    std::fs::copy(native_probe::executable(), &source).unwrap();
    source
}

#[test]
fn workers_share_one_copy_until_their_executable_changes() {
    let folder = Folder::new();
    let source = source(folder.path());
    let first = runtime(&source, &|| Ok(())).unwrap();
    let second = runtime(&source, &|| Ok(())).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    let old = first.root.clone();
    drop((first, second));
    assert!(old.join("worker.exe").exists());

    use std::io::Write;
    let mut file = OpenOptions::new().append(true).open(&source).unwrap();
    file.write_all(b"updated").unwrap();
    drop(file);
    let updated = runtime(&source, &|| Ok(())).unwrap();
    assert_ne!(updated.root, old);
    assert!(!old.exists(), "the replaced copy was not removed");
    assert_eq!(
        std::fs::read(updated.root.join("worker.exe")).unwrap(),
        std::fs::read(&source).unwrap()
    );
}

#[test]
fn a_shared_copy_cannot_be_written_or_removed_while_it_is_kept() {
    let folder = Folder::new();
    let kept = runtime(&source(folder.path()), &|| Ok(())).unwrap();
    let binary = kept.root.join("worker.exe");
    drop(kept);
    assert!(OpenOptions::new().write(true).open(&binary).is_err());
    assert!(std::fs::remove_file(&binary).is_err());
    assert!(std::fs::rename(&binary, binary.with_extension("old")).is_err());
}

#[test]
fn a_worker_waiting_for_a_copy_can_be_cancelled() {
    let folder = Folder::new();
    let source = source(folder.path());
    runtime(&source, &|| Ok(())).unwrap();
    let slot =
        SLOTS.lock().unwrap().as_ref().unwrap()[&crate::app_paths::real_path(&source)].clone();
    let _staging = slot.lock().unwrap();
    let calls = std::cell::Cell::new(0);
    let error = runtime(&source, &|| {
        calls.set(calls.get() + 1);
        if calls.get() == 3 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    })
    .err()
    .expect("the wait ignored its cancellation");
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}
