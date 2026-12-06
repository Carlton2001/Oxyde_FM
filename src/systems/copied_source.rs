//! Keep initial Move sources and published copies held until source deletion.
use super::file_copy::CopiedFile;
use crate::platform::platform;
use std::fs::File;
use std::io;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

pub(super) struct CopiedSource {
    file: File,
    path: PathBuf,
    _parents: super::path_parents::HeldParents,
    /// The hash read beside the copy's verification, with the state that shows the
    /// file unchanged since: removal then needs no second read.
    early: std::sync::OnceLock<(String, State)>,
}

/// What any write to a file changes, the change time above all.
#[derive(Clone, Copy, PartialEq, Eq)]
struct State {
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}
impl CopiedSource {
    #[cfg(test)]
    pub fn open(path: &Path) -> io::Result<Self> {
        let parents = super::path_parents::HeldParents::new(path)?;
        let file = parents.open_file(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || platform().file_attributes(&metadata, "").2 {
            return Err(io::Error::other("Move source is not an ordinary file"));
        }
        Ok(Self {
            file,
            path: path.into(),
            _parents: parents,
            early: Default::default(),
        })
    }
    pub fn open_selected(selected: &super::source_selection::SelectedFile) -> io::Result<Self> {
        let parents = selected.parents()?;
        let path = selected.resolved_path();
        let file = parents
            .open_file(&path)
            .map_err(|error| selected.open_error(error))?;
        selected.verify(&file)?;
        Ok(Self {
            file,
            path,
            _parents: parents,
            early: Default::default(),
        })
    }
    pub fn file(&self) -> &File {
        &self.file
    }
    pub fn parents(&self) -> &super::path_parents::HeldParents {
        &self._parents
    }
    /// The file's state, where the system gives a change time that every write moves.
    /// None on Windows, whose moves read their source back before removing it.
    fn state(&self) -> io::Result<Option<State>> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = self.file.metadata()?;
            Ok(Some(State {
                length: metadata.len(),
                modified: (metadata.mtime(), metadata.mtime_nsec()),
                changed: (metadata.ctime(), metadata.ctime_nsec()),
            }))
        }
        #[cfg(not(unix))]
        {
            Ok(None)
        }
    }

    /// Reads the source back while its copy is read back, each from its own device.
    /// Kept only if the file did not change during the read; any failure leaves
    /// `verify` to read it again.
    pub fn hash_alongside(&self, checkpoint: &mut dyn FnMut() -> io::Result<()>) {
        let Ok(Some(before)) = self.state() else {
            return;
        };
        let _verifying = super::copy_stages::enter(super::copy_stages::CopyStage::VerifyingSource);
        let Ok((hash, _)) = super::copy_hash::hash(&self.file, checkpoint) else {
            return;
        };
        if matches!(self.state(), Ok(Some(after)) if after == before) {
            let _ = self.early.set((hash, before));
        }
    }

    pub fn verify(
        &mut self,
        expected: &str,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some((hash, state)) = self.early.get() {
            if hash == expected && self.state()?.as_ref() == Some(state) {
                return Ok(());
            }
        }
        let _verifying = super::copy_stages::enter(super::copy_stages::CopyStage::VerifyingSource);
        // Read like the copy, by position on a helper thread past a few MiB.
        let (hash, _) = super::copy_hash::hash(&self.file, checkpoint)?;
        if hash != expected {
            return Err(io::Error::other(format!(
                "Copied move source changed: {}",
                self.path.display()
            )));
        }
        Ok(())
    }
    /// Requires successful verification while retaining this same source handle.
    pub fn remove_verified(self, checkpoint: &mut dyn FnMut() -> io::Result<()>) -> io::Result<()> {
        checkpoint()?;
        let _removing = super::copy_stages::enter(super::copy_stages::CopyStage::RemovingSource);
        platform().remove_open_file(&self.file, &self.path)
    }
    pub fn finish(
        mut self,
        output: CopiedFile,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        // The copied file remains held throughout verification/deletion; it
        // cannot be replaced or written through an incompatible Windows handle.
        self.verify(&output.hash, checkpoint)?;
        self.remove_verified(checkpoint)?;
        drop(output.file);
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use std::fs;
    use std::io::ErrorKind;

    #[test]
    fn a_move_counts_its_copy_and_its_source_as_verified_and_leaves_no_stage() {
        use crate::systems::copy_stages::{CopyStages, Scope};
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&source, vec![7u8; 300_000]).unwrap();
        let stages = std::sync::Arc::new(CopyStages::default());
        let _scope = Scope::enter(Some(stages.clone()));
        let held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        assert_eq!(stages.verified(), 300_000);
        held.finish(output, &mut || Ok(())).unwrap();
        assert_eq!(stages.verified(), 600_000);
        assert_eq!(stages.stage(), None);
        assert!(!source.exists());
    }

    #[test]
    fn initial_move_holds_source_and_destination_until_verified_deletion() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&source, b"source data").unwrap();
        fs::write(root.path().join("source:extra"), b"stream data").unwrap();
        let held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        assert!(fs::File::options().write(true).open(&source).is_err());
        assert!(fs::remove_file(&source).is_err());
        assert!(fs::rename(&source, root.path().join("foreign")).is_err());
        assert!(fs::File::options().write(true).open(&destination).is_err());
        assert!(fs::remove_file(&destination).is_err());
        held.finish(output, &mut || Ok(())).unwrap();
        assert!(!source.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"source data");
        assert_eq!(
            fs::read(root.path().join("destination:extra")).unwrap(),
            b"stream data"
        );
        assert!(fs::File::options().write(true).open(&destination).is_ok());
    }

    #[test]
    fn changed_source_hash_is_refused_without_deleting_either_file() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&source, b"copied contents").unwrap();
        super::super::file_copy::copy(&source, &destination, false, &mut |_| Ok(())).unwrap();
        let hash = blake3::hash(b"copied contents").to_hex().to_string();
        fs::write(&source, b"foreign modification").unwrap();
        let held = CopiedSource::open(&source).unwrap();
        let output = CopiedFile {
            file: platform().open_file_for_move(&destination).unwrap(),
            hash,
            _parents: super::super::path_parents::HeldParents::new(&destination).unwrap(),
        };
        let error = held.finish(output, &mut || Ok(())).unwrap_err();
        assert!(error.to_string().contains("source changed"));
        assert_eq!(fs::read(source).unwrap(), b"foreign modification");
        assert_eq!(fs::read(destination).unwrap(), b"copied contents");
    }

    #[test]
    fn cancellation_during_source_verification_keeps_both_files() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&source, vec![0x42; 256 * 1024]).unwrap();
        let held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        let mut checks = 0;
        let error = held
            .finish(output, &mut || {
                checks += 1;
                if checks == 2 {
                    return Err(io::Error::new(
                        ErrorKind::Interrupted,
                        "injected verification cancellation",
                    ));
                }
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "injected verification cancellation");
        assert_eq!(fs::read(&source).unwrap(), fs::read(&destination).unwrap());
        assert!(fs::File::options().write(true).open(source).is_ok());
        assert!(fs::File::options().write(true).open(destination).is_ok());
    }

    #[test]
    fn refused_source_deletion_keeps_both_copies_and_releases_handles() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&source, b"readonly contents").unwrap();
        let mut permissions = fs::metadata(&source).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&source, permissions).unwrap();
        let held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        let error = held.finish(output, &mut || Ok(())).unwrap_err();
        for path in [&source, &destination] {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            assert!(permissions.readonly());
            permissions.set_readonly(false);
            fs::set_permissions(path, permissions).unwrap();
            assert!(fs::File::options().write(true).open(path).is_ok());
        }
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert_eq!(fs::read(source).unwrap(), b"readonly contents");
        assert_eq!(fs::read(destination).unwrap(), b"readonly contents");
    }
}

#[cfg(all(test, unix))]
#[path = "copied_source/tests/alongside.rs"]
mod alongside_tests;
