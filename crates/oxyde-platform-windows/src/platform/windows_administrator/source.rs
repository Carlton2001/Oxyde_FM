//! A file of the user the elevated side reads by its path. Another put there meanwhile would be
//! read with an administrator's rights, and its copy could be open to the user: neither the file
//! nor a folder above it can be replaced nor written while it is held. Opened to be read, it
//! holds nothing its user could not read.
use super::super::windows_no_reparse::open_relative;
use super::super::windows_source_selection::READ_CONTENTS;
use oxyde_platform_api::systems::path_parents::HeldParents;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

const BLOCK: usize = 1 << 20;
const FILE_OPEN: u32 = 1;

pub(super) struct HeldSource {
    _parents: Arc<HeldParents>,
    file: File,
    path: PathBuf,
}

impl HeldSource {
    pub(super) fn new(source: &Path) -> io::Result<Self> {
        Self::below(Arc::new(HeldParents::new(source)?), source)
    }

    /// `parents` holds the folder of `source`.
    pub(super) fn below(parents: Arc<HeldParents>, source: &Path) -> io::Result<Self> {
        let path = parents.resolved_path(source)?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let file = open_relative(
            parents.directory(),
            name,
            false,
            READ_CONTENTS,
            FILE_SHARE_READ.0,
            FILE_OPEN,
        )?;
        Ok(Self {
            _parents: parents,
            file,
            path,
        })
    }

    /// Without a link nor a drive letter of the user alone.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Reads `made` with the user's rights: it holds what this file holds.
    pub(super) fn check_copy(&self, made: &Path) -> io::Result<()> {
        let copy = match File::open(made) {
            Ok(copy) => copy,
            // Its folder lets nobody else read it.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                log::info!("{} cannot be read back: {error}", made.display());
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        (&self.file).rewind()?;
        if same_contents(&self.file, &copy)? {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} does not hold what was copied", made.display()),
        ))
    }
}

fn same_contents(mut left: &File, mut right: &File) -> io::Result<bool> {
    if left.metadata()?.len() != right.metadata()?.len() {
        return Ok(false);
    }
    let (mut ours, mut theirs) = (Vec::with_capacity(BLOCK), Vec::with_capacity(BLOCK));
    loop {
        ours.clear();
        theirs.clear();
        left.by_ref().take(BLOCK as u64).read_to_end(&mut ours)?;
        right.by_ref().take(BLOCK as u64).read_to_end(&mut theirs)?;
        if ours != theirs {
            return Ok(false);
        }
        if ours.is_empty() {
            return Ok(true);
        }
    }
}
