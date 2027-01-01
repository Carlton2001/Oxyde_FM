//! Hold both the requested namespace and resolved directory parents on Windows.
use super::kept_handles::{HandleRoom, KeptFile};
use crate::platform::platform;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The handles are shared, not duplicated: the files of one folder bind the same
/// handles, where each file held its own copies (M57).
pub struct HeldParents {
    _handles: Vec<Arc<KeptFile>>,
    directory: Arc<KeptFile>,
    resolved: PathBuf,
}
impl HeldParents {
    pub fn new(file: &Path) -> io::Result<Self> {
        Self::new_on(platform(), file)
    }

    /// Their handles counted apart from those a leak would pile up, for an operation that
    /// keeps the guards of many folders.
    pub fn counted(file: &Path) -> io::Result<Self> {
        Self::counted_in(file, &HandleRoom::unbounded())
    }

    /// Their handles counted where the operation counts its own, and never refused.
    pub fn counted_in(file: &Path, room: &HandleRoom) -> io::Result<Self> {
        Self::held_in(platform(), file, room)
    }

    pub(crate) fn new_on<P: crate::platform::Platform + ?Sized>(
        service: &P,
        file: &Path,
    ) -> io::Result<Self> {
        Self::held_in(service, file, &HandleRoom::default())
    }

    fn held_in<P: crate::platform::Platform + ?Sized>(
        service: &P,
        file: &Path,
        room: &HandleRoom,
    ) -> io::Result<Self> {
        let absolute = std::path::absolute(file)?;
        let parent = absolute
            .parent()
            .ok_or_else(|| io::Error::other("Path has no parent"))?;
        let mut handles = Vec::new();
        // Existing junctions are usable. Hold their names and resolved parents.
        // This does not prevent attribute-only reparse mutation: these guards
        // provide parent rename protection, not complete path confinement.
        // A network server refuses any open of a folder the user may only
        // traverse: such an ancestor cannot be held, and stays renamable. A
        // local volume keeps refusing.
        let mut hold = |ancestor: &Path| {
            let count = room.keep_unbounded();
            match service.hold_operation_directory(ancestor) {
                Ok(handle) => {
                    handles.push(Arc::new(KeptFile::new(handle, count)));
                    Ok(())
                }
                Err(error)
                    if error.kind() == io::ErrorKind::PermissionDenied
                        && service.is_network_path(ancestor) =>
                {
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        for ancestor in parent.ancestors().collect::<Vec<_>>().into_iter().rev() {
            hold(ancestor)?;
        }
        let resolved = service.canonical_path(parent)?;
        for ancestor in resolved.ancestors().collect::<Vec<_>>().into_iter().rev() {
            hold(ancestor)?;
        }
        let count = room.keep_unbounded();
        let directory = service.hold_resolved_operation_directory(&resolved)?;
        let directory = Arc::new(KeptFile::new(directory, count));
        if service.canonical_path(parent)? != resolved {
            return Err(io::Error::other("File parent changed during the operation"));
        }
        Ok(Self {
            _handles: handles,
            directory,
            resolved,
        })
    }

    /// Whether every name leading to this folder is frozen until these guards are dropped.
    pub fn names_are_fixed(&self) -> bool {
        platform().held_names_are_fixed(&self._handles, &self.directory, &self.resolved)
    }

    /// Whether `folder` still leads to the held one: a drive letter can change meanwhile.
    pub fn reached_by(&self, folder: &Path) -> bool {
        platform()
            .canonical_path(folder)
            .is_ok_and(|resolved| resolved == self.resolved)
    }

    pub fn directory(&self) -> &File {
        &self.directory
    }

    /// The bound folder, for children bound beneath it.
    pub fn shared_directory(&self) -> Arc<KeptFile> {
        self.directory.clone()
    }

    pub fn resolved_directory(&self) -> &Path {
        &self.resolved
    }

    pub fn with_bound_directory(
        &self,
        directory: Arc<KeptFile>,
        mut ancestors: Vec<Arc<KeptFile>>,
        resolved: PathBuf,
    ) -> io::Result<Self> {
        let mut handles = self._handles.clone();
        handles.append(&mut ancestors);
        Ok(Self {
            _handles: handles,
            directory,
            resolved,
        })
    }

    pub fn resolved_path(&self, path: &Path) -> io::Result<PathBuf> {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Operation path has no file name"))?;
        Ok(self.resolved.join(name))
    }

    pub fn open_file(&self, path: &Path) -> io::Result<File> {
        platform().open_operation_file(self.directory(), &self.resolved_path(path)?, true)
    }

    pub fn open_mutation(&self, path: &Path) -> io::Result<File> {
        // Moving/deleting does not need permission to read the file's contents.
        platform().open_operation_file(self.directory(), &self.resolved_path(path)?, false)
    }

    pub fn rename(
        &self,
        file: &File,
        source: &Path,
        destination: &Path,
        replace: bool,
    ) -> io::Result<()> {
        platform().rename_operation_file(
            file,
            source,
            self.directory(),
            &self.resolved_path(destination)?,
            replace,
        )
    }
}

/// The guards of the folder being worked in, kept from one entry to the next: taking those
/// of every ancestor again for each file was most of the time of a long list. Only a folder
/// whose names are frozen meanwhile keeps them (local, without a link; never on Linux), and
/// its path is resolved again for each entry.
#[derive(Default)]
pub struct SharedParents {
    kept: Option<Guards>,
    /// Whether their handles are counted.
    counted: bool,
    /// Whether any folder keeps its guards.
    reading: bool,
}

struct Guards {
    folder: PathBuf,
    parents: Arc<HeldParents>,
    fixed: bool,
}

impl Guards {
    fn serve(&mut self, folder: &Path, reading: bool) -> bool {
        self.fixed =
            self.folder == folder && (self.fixed || reading || self.parents.names_are_fixed());
        self.fixed && self.parents.reached_by(folder)
    }
}

impl SharedParents {
    /// For an operation that keeps the guards of many folders until its end: the leak guard
    /// leaves them out.
    pub fn counted() -> Self {
        Self {
            counted: true,
            ..Self::default()
        }
    }

    /// For entries only read, whose folder and identity are proven again under other guards
    /// before any change: a folder keeps its guards wherever it is.
    pub fn reading() -> Self {
        Self {
            reading: true,
            ..Self::default()
        }
    }

    pub fn of(&mut self, path: &Path) -> io::Result<&Arc<HeldParents>> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let reading = self.reading;
        // Released before the next ones are taken: this entry may be the folder itself.
        let kept = self
            .kept
            .take()
            .and_then(|mut guards| guards.serve(folder, reading).then_some(guards));
        let guards = match kept {
            Some(guards) => guards,
            None => Guards {
                folder: folder.to_owned(),
                parents: Arc::new(if self.counted {
                    HeldParents::counted(path)?
                } else {
                    HeldParents::new(path)?
                }),
                fixed: false,
            },
        };
        Ok(&self.kept.insert(guards).parents)
    }
}
