//! Keep copied archive-transfer sources alive through publication and native deletion.
use super::source_selection::SelectedLink;
use super::{
    copied_source::CopiedSource, destination_tree::DestinationTree, file_copy::CopiedFile,
    kept_handles::KeptHandle, source_directories::SourceDirectories,
};
use crate::models::error::MOVED_COPY_GONE;
use crate::platform::{platform, FileIdentity, LinkTarget};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Entry {
    path: PathBuf,
    destination: PathBuf,
    source: CopiedSource,
    output: CopiedFile,
    _handles: [KeptHandle; 2],
}

/// A link moved from or to an archive.
pub(super) struct MovedLink {
    pub path: PathBuf,
    pub source: LinkSource,
    pub destination: PathBuf,
    /// The link made on the disk. One that enters an archive is read back in it.
    pub created: Option<(File, LinkTarget)>,
    pub _handles: [KeptHandle; 2],
}

pub(super) enum LinkSource {
    /// The file that stands for it in a view.
    Held(CopiedSource),
    Disk(SelectedLink),
}

impl MovedLink {
    /// Whether the new link is in its place, with its target, and the source as it was.
    fn verify(&self) -> io::Result<()> {
        if let Some((created, target)) = &self.created {
            let found = platform().source_link_target(created, &created.metadata()?);
            if !platform().leads_to(&self.destination, created)?
                || found.transpose()?.as_ref() != Some(target)
            {
                return Err(io::Error::other(MOVED_COPY_GONE));
            }
        }
        match &self.source {
            LinkSource::Held(_) => Ok(()),
            LinkSource::Disk(link) => link.verify(),
        }
    }

    fn remove(
        &mut self,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        published: &mut Published<'_>,
    ) -> io::Result<FileIdentity> {
        checkpoint()?;
        self.verify()?;
        if !published()? {
            return Err(io::Error::other(MOVED_COPY_GONE));
        }
        match &mut self.source {
            LinkSource::Held(file) => {
                let identity = platform().file_identity(file.held()?)?;
                file.remove_verified(checkpoint)?;
                Ok(identity)
            }
            LinkSource::Disk(link) => {
                let identity = platform().file_identity(&link.proof()?)?;
                link.remove()?;
                Ok(identity)
            }
        }
    }
}

/// Told of a source that cannot be removed and of its destination: whether to try again.
type Refused<'a> = dyn FnMut(&Path, &Path, io::Error) -> io::Result<bool> + 'a;

/// Whether the archive that took the copies is still the one published.
type Published<'a> = dyn FnMut() -> io::Result<bool> + 'a;

/// What a move left at its destination once its source is gone.
struct Moved {
    destination: PathBuf,
    file: File,
    _parents: Option<super::path_parents::HeldParents>,
    _handles: [KeptHandle; 2],
}

fn unremoved(source: &Path, error: io::Error) -> io::Error {
    let message = format!("Copied destination, but cannot remove source {source:?}: {error}");
    io::Error::new(error.kind(), message)
}

#[derive(Default)]
pub struct ArchiveMoveSources {
    entries: Vec<Entry>,
    links: Vec<MovedLink>,
    /// Out of the views, whose archives are still to be written without them.
    moved: Vec<Moved>,
    verified: bool,
    directories: SourceDirectories,
    destination: Option<Arc<DestinationTree>>,
}

impl ArchiveMoveSources {
    pub(super) fn retain_directories(
        &mut self,
        directories: SourceDirectories,
        destination: Arc<DestinationTree>,
    ) {
        self.directories = directories;
        self.destination = Some(destination);
    }

    pub fn remove_directories_matching(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        removed: &mut dyn FnMut(&Path, &Path),
    ) -> io::Result<()> {
        self.remove_directories_matching_observed(
            matches,
            checkpoint,
            &mut |source, destination, _| {
                removed(source, destination);
                Ok(())
            },
        )
    }
    pub fn remove_directories_matching_observed(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        removed: &mut dyn FnMut(&Path, &Path, crate::platform::FileIdentity) -> io::Result<()>,
    ) -> io::Result<()> {
        if !self.verified {
            return Err(io::Error::other(
                "Archive move source has not been verified",
            ));
        }
        let Some(destination) = &self.destination else {
            return Ok(());
        };
        self.directories.remove_matching_observed(
            matches,
            checkpoint,
            &mut |path, checkpoint| destination.check_directory(path, checkpoint),
            removed,
        )
    }
    pub(super) fn record(
        &mut self,
        path: PathBuf,
        destination: PathBuf,
        source: CopiedSource,
        output: CopiedFile,
        handles: [KeptHandle; 2],
    ) {
        self.verified = false;
        self.entries.push(Entry {
            path,
            destination,
            source,
            output,
            _handles: handles,
        });
    }

    pub(super) fn record_link(&mut self, link: MovedLink) {
        self.verified = false;
        self.links.push(link);
    }

    /// The copies by path, read through the handles this move holds.
    pub fn retained_outputs(
        &self,
    ) -> io::Result<std::collections::HashMap<PathBuf, &std::fs::File>> {
        let kept = self.entries.iter().map(|entry| {
            (
                &entry.output._parents,
                &entry.destination,
                &entry.output.file,
            )
        });
        // Those whose source is gone too: nobody else opens them.
        let moved = self.moved.iter().filter_map(|moved| {
            let parents = moved._parents.as_ref()?;
            Some((parents, &moved.destination, &moved.file))
        });
        kept.chain(moved)
            .map(|(parents, path, file)| Ok((parents.resolved_path(path)?, file)))
            .collect()
    }
    pub fn verify_all(&mut self, checkpoint: &mut dyn FnMut() -> io::Result<()>) -> io::Result<()> {
        self.verified = false;
        if let Some(destination) = &self.destination {
            destination.check_all(checkpoint)?;
        }
        // Verify the entire batch before any source deletion. Windows denies data
        // writes/replacement throughout verification, publication and removal.
        for entry in &mut self.entries {
            entry.source.verify_copy(&entry.output, checkpoint)?;
        }
        for link in &self.links {
            checkpoint()?;
            link.verify()?;
        }
        self.verified = true;
        Ok(())
    }

    /// Checks what was moved out of the views, right before their archives lose it for good.
    pub fn moved_out(&self) -> io::Result<()> {
        for moved in &self.moved {
            if !platform().leads_to(&moved.destination, &moved.file)? {
                let gone = format!("{MOVED_COPY_GONE}: {:?}", moved.destination);
                return Err(io::Error::other(gone));
            }
        }
        Ok(())
    }

    /// Each source and its copy are checked again before its removal, and so is `published`:
    /// a question may have lasted. `refused` tells whether a source that cannot be removed,
    /// with its destination, is tried again: it stays otherwise.
    pub fn remove_matching(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        published: &mut Published<'_>,
        refused: &mut Refused<'_>,
    ) -> io::Result<()> {
        let removed = &mut |_: &Path, _| Ok(());
        self.remove_entries(matches, checkpoint, published, refused, removed)?;
        self.moved.clear();
        Ok(())
    }
    pub fn remove_matching_observed(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        removed: &mut dyn FnMut(&Path, crate::platform::FileIdentity) -> io::Result<()>,
    ) -> io::Result<()> {
        let (published, stops) = (&mut || Ok(true), &mut |_: &Path, _: &Path, error| {
            Err(error)
        });
        self.remove_entries(matches, checkpoint, published, stops, removed)
    }
    fn remove_entries(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        published: &mut Published<'_>,
        refused: &mut Refused<'_>,
        removed: &mut dyn FnMut(&Path, crate::platform::FileIdentity) -> io::Result<()>,
    ) -> io::Result<()> {
        if !self.verified {
            return Err(io::Error::other(
                "Archive move source has not been verified",
            ));
        }
        let entries = std::mem::take(&mut self.entries);
        for mut entry in entries {
            if !matches(&entry.path) {
                self.entries.push(entry);
                continue;
            }
            let identity = crate::platform::platform().file_identity(entry.source.file())?;
            let gone = loop {
                let output = &entry.output;
                match entry.source.remove_published(output, checkpoint, published) {
                    Ok(()) => break true,
                    Err(error) => {
                        let error = unremoved(&entry.path, error);
                        if !refused(&entry.path, &entry.destination, error)? {
                            break false;
                        }
                    }
                }
            };
            drop(entry.source);
            if !gone {
                continue;
            }
            removed(&entry.path, identity)?;
            // Kept until the archive it left is written without it.
            let CopiedFile {
                file,
                path,
                _parents,
                ..
            } = entry.output;
            self.moved.push(Moved {
                destination: path,
                file,
                _parents: Some(_parents),
                _handles: entry._handles,
            });
        }
        for mut link in std::mem::take(&mut self.links) {
            if !matches(&link.path) {
                self.links.push(link);
                continue;
            }
            let identity = loop {
                match link.remove(checkpoint, published) {
                    Ok(identity) => break Some(identity),
                    Err(error) => {
                        let error = unremoved(&link.path, error);
                        if !refused(&link.path, &link.destination, error)? {
                            break None;
                        }
                    }
                }
            };
            let Some(identity) = identity else {
                continue;
            };
            let MovedLink {
                path,
                source,
                destination,
                created,
                _handles,
            } = link;
            drop(source);
            removed(&path, identity)?;
            if let Some((file, _)) = created {
                self.moved.push(Moved {
                    destination,
                    file,
                    _parents: None,
                    _handles,
                });
            }
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use std::fs;

    fn stop(_: &Path, _: &Path, error: io::Error) -> io::Result<bool> {
        Err(error)
    }

    fn there() -> io::Result<bool> {
        Ok(true)
    }

    fn record(moves: &mut ArchiveMoveSources, source: &Path, destination: &Path) {
        let room = super::super::kept_handles::HandleRoom::default();
        let held = CopiedSource::open(source).unwrap();
        let output = super::super::file_copy::copy_with_source(
            source,
            destination,
            false,
            Some(held.file()),
            &mut |_| Ok(()),
        )
        .unwrap();
        moves.record(
            source.to_path_buf(),
            destination.to_path_buf(),
            held,
            output,
            [room.keep().unwrap(), room.keep().unwrap()],
        );
    }

    #[test]
    fn archive_move_sources_keep_both_files_until_publication_and_release_on_failure() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let output = root.path().join("output");
        fs::write(&source, b"chosen data").unwrap();
        let mut moves = ArchiveMoveSources::default();
        record(&mut moves, &source, &output);
        moves.verify_all(&mut || Ok(())).unwrap();
        for path in [&source, &output] {
            assert!(fs::OpenOptions::new().write(true).open(path).is_err());
            assert!(fs::remove_file(path).is_err());
        }
        // Simulate returning before source deletion when publication fails.
        drop(moves);
        for path in [&source, &output] {
            assert_eq!(fs::read(path).unwrap(), b"chosen data");
            assert!(fs::OpenOptions::new().write(true).open(path).is_ok());
        }
    }

    #[test]
    fn archive_move_sources_remove_the_original_after_parent_junction_retargeting() {
        use crate::platform::windows_reparse_tests::{junction, Retarget};
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        let outside = root.path().join("outside");
        let link = root.path().join("link");
        let template = root.path().join("template");
        fs::create_dir(&chosen).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(chosen.join("file"), b"chosen data").unwrap();
        fs::write(outside.join("file"), b"foreign witness").unwrap();
        junction(&link, &chosen);
        junction(&template, &outside);
        let retarget = Retarget::new(&link, &template);
        let output = root.path().join("output");
        let mut moves = ArchiveMoveSources::default();
        record(&mut moves, &link.join("file"), &output);
        moves.verify_all(&mut || Ok(())).unwrap();
        moves
            .remove_matching(
                &|_| true,
                &mut || {
                    retarget.apply();
                    Ok(())
                },
                &mut there,
                &mut stop,
            )
            .unwrap();
        assert_eq!(fs::read(outside.join("file")).unwrap(), b"foreign witness");
        assert!(!chosen.join("file").exists());
        assert_eq!(fs::read(&output).unwrap(), b"chosen data");
        drop(moves);
        drop(retarget);
        fs::remove_dir(&link).unwrap();
        fs::remove_dir(&template).unwrap();
    }

    #[test]
    fn archive_move_sources_require_verification_of_the_entire_batch() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::write(&first, b"first").unwrap();
        fs::write(&second, b"second").unwrap();
        let mut moves = ArchiveMoveSources::default();
        record(&mut moves, &first, &root.path().join("first-output"));
        record(&mut moves, &second, &root.path().join("second-output"));
        moves.entries[1].output.content = crate::models::content::CopiedContent::Hash(
            blake3::hash(b"different").to_hex().to_string(),
        );
        assert!(moves
            .remove_matching(&|_| true, &mut || Ok(()), &mut there, &mut stop)
            .is_err());
        assert!(moves.verify_all(&mut || Ok(())).is_err());
        assert!(moves
            .remove_matching(&|path| path == first, &mut || Ok(()), &mut there, &mut stop)
            .is_err());
        drop(moves);
        assert_eq!(fs::read(first).unwrap(), b"first");
        assert_eq!(fs::read(second).unwrap(), b"second");
    }

    #[test]
    fn archive_move_sources_cancel_before_deletion_and_release_handles() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let output = root.path().join("output");
        fs::write(&source, b"data").unwrap();
        let mut moves = ArchiveMoveSources::default();
        record(&mut moves, &source, &output);
        moves.verify_all(&mut || Ok(())).unwrap();
        let error = moves
            .remove_matching(
                &|_| true,
                &mut || Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled")),
                &mut there,
                &mut stop,
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        drop(moves);
        assert_eq!(fs::read(&source).unwrap(), b"data");
        assert_eq!(fs::read(&output).unwrap(), b"data");
        fs::rename(&source, root.path().join("released")).unwrap();
    }

    #[test]
    fn archive_move_sources_separate_staging_removal_from_real_source_deletion() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("staged");
        let real = root.path().join("real");
        fs::write(&staged, b"virtual data").unwrap();
        fs::write(&real, b"real data").unwrap();
        let mut moves = ArchiveMoveSources::default();
        record(&mut moves, &staged, &root.path().join("staged-output"));
        record(&mut moves, &real, &root.path().join("real-output"));
        moves.verify_all(&mut || Ok(())).unwrap();
        moves
            .remove_matching(
                &|path| path == staged,
                &mut || Ok(()),
                &mut there,
                &mut stop,
            )
            .unwrap();
        assert!(!staged.exists());
        assert!(real.is_file());
        assert!(fs::remove_file(&real).is_err());
        moves
            .remove_matching(&|path| path == real, &mut || Ok(()), &mut there, &mut stop)
            .unwrap();
        assert!(!real.exists());
        assert_eq!(
            fs::read(root.path().join("real-output")).unwrap(),
            b"real data"
        );
    }
}
