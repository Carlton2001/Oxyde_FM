//! Keep initial Move sources and published copies held until source deletion.
use super::file_copy::CopiedFile;
use super::source_reading::{SourceRead, State};
use crate::models::content::{CopiedContent, FileStamp};
use crate::models::error::{MOVED_COPY_GONE, MOVED_SOURCE_CHANGED};
use crate::platform::platform;
use std::fs::File;
use std::io;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

pub(super) struct CopiedSource {
    /// None once removed.
    file: Option<File>,
    path: PathBuf,
    _parents: super::path_parents::HeldParents,
    /// The hash read beside the copy, with the state that shows the file unchanged
    /// since: removal then needs no second read.
    early: Option<SourceRead>,
}
impl CopiedSource {
    #[cfg(test)]
    pub fn open(path: &Path) -> io::Result<Self> {
        let parents = super::path_parents::HeldParents::new(path)?;
        let file = parents.open_file(path)?;
        let metadata = file.metadata()?;
        if !platform().is_ordinary_file(&file, &metadata) {
            return Err(io::Error::other("Move source is not an ordinary file"));
        }
        Ok(Self {
            file: Some(file),
            path: path.into(),
            _parents: parents,
            early: None,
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
            file: Some(file),
            path,
            _parents: parents,
            early: None,
        })
    }
    pub fn file(&self) -> &File {
        self.file.as_ref().expect("a source is held until removed")
    }
    /// Why this source could not go once copied, as far as the system tells before: a folder
    /// or a volume without the right to write. Windows tells nothing.
    pub fn stays(&self) -> Option<io::Error> {
        let folder = self._parents.resolved_directory();
        // GVfs says so of the cameras that take no file, which may still delete theirs.
        if platform().device_root(folder).is_some() {
            return None;
        }
        platform().folder_write_refusal(folder)
    }
    pub fn parents(&self) -> &super::path_parents::HeldParents {
        &self._parents
    }
    /// What the copy read of this source. On Windows, the handle kept here has denied
    /// every writer since before the copy.
    pub fn read_beside_copy(&mut self, read: Option<SourceRead>) {
        self.early = read;
    }

    pub fn verify(
        &mut self,
        expected: &str,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(read) = &self.early {
            if read.hash == expected && State::of(self.file())? == read.state {
                return Ok(());
            }
        }
        let _verifying = super::copy_stages::enter(super::copy_stages::CopyStage::VerifyingSource);
        // Read like the copy, by position on a helper thread past a few MiB.
        let (hash, _) = super::copy_hash::hash(self.file(), checkpoint)?;
        if hash != expected {
            return Err(self.changed());
        }
        Ok(())
    }
    fn changed(&self) -> io::Error {
        io::Error::other(format!("{MOVED_SOURCE_CHANGED}: {}", self.path.display()))
    }
    /// Verifies this source against its kept copy.
    pub fn verify_copy(
        &mut self,
        output: &CopiedFile,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let shared = match &output.content {
            CopiedContent::Hash(hash) => return self.verify(hash, checkpoint),
            CopiedContent::Shared(shared) => shared,
        };
        // Its blocks are the copy's as long as nothing wrote it.
        if FileStamp::of(self.file())? == Some(shared.source) {
            super::copy_stages::verified(shared.source.length());
            return Ok(());
        }
        let (copied, _) = super::copy_hash::hash_uncounted(&output.file, checkpoint)?;
        self.verify(&copied, checkpoint)
    }
    /// Requires successful verification while retaining this same source handle.
    pub fn remove_verified(
        &mut self,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        checkpoint()?;
        let _removing = super::copy_stages::enter(super::copy_stages::CopyStage::RemovingSource);
        let identity = platform().file_identity(self.file())?;
        platform().remove_open_file(self.file(), &self.path)?;
        self.file = None;
        let folder = self._parents.directory();
        let Err(refused) = platform().confirm_removal(folder, &self.path, identity) else {
            return Ok(());
        };
        // Held as before, to be asked about and tried again.
        self.file = Some(self._parents.open_file(&self.path)?);
        Err(refused)
    }
    #[cfg(all(test, target_os = "windows"))]
    pub fn finish(
        mut self,
        output: CopiedFile,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        self.remove_copied(&output, checkpoint)
    }
    /// Removes this source once `output` proves its copy, still at its destination. Refused,
    /// both stay held.
    pub fn remove_copied(
        &mut self,
        output: &CopiedFile,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        // A removal refused without a word left another file, or none, under the name.
        if self.file.is_none() {
            return Err(self.changed());
        }
        // The copied file remains held throughout verification/deletion; it
        // cannot be replaced or written through an incompatible Windows handle.
        self.verify_copy(output, checkpoint)?;
        // Waits during a pause: the name is checked after it.
        checkpoint()?;
        if !output.at_its_destination()? {
            return Err(io::Error::other(MOVED_COPY_GONE));
        }
        self.remove_verified(&mut || Ok(())).map_err(|error| {
            // Many editors save by putting another file under the name.
            let replaced = self
                .file
                .as_ref()
                .is_some_and(|file| platform().leads_to(&self.path, file).is_ok_and(|it| !it))
                && self.path.symlink_metadata().is_ok();
            if replaced {
                self.changed()
            } else {
                error
            }
        })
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
            content: CopiedContent::Hash(hash),
            source: None,
            path: destination.clone(),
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
        // Windows keeps the file of a program that runs.
        let shell = std::env::var_os("ComSpec").unwrap();
        fs::copy(shell, &source).unwrap();
        let mut running = std::process::Command::new(&source)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let held = CopiedSource::open(&source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            &source,
            &destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        let result = held.finish(output, &mut || Ok(()));
        running.kill().unwrap();
        running.wait().unwrap();
        assert_eq!(result.unwrap_err().kind(), ErrorKind::PermissionDenied);
        for path in [&source, &destination] {
            assert!(fs::File::options().write(true).open(path).is_ok());
        }
        assert_eq!(fs::read(source).unwrap(), fs::read(destination).unwrap());
    }
}

#[cfg(all(test, unix))]
#[path = "copied_source/tests/alongside.rs"]
mod alongside_tests;
