//! Bind optional preview-cache publication to native directory and file handles.
use std::fs::File;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};

fn ordinary_directory(directory: &File) -> io::Result<()> {
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other(
            "Preview cache parent is not an ordinary directory",
        ));
    }
    Ok(())
}

fn ensure_parents(parent: &Path) -> io::Result<Vec<File>> {
    let mut held: Vec<File> = Vec::new();
    for ancestor in parent.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let directory = if let Some(previous) = held.last() {
            ordinary_directory(previous)?;
            let leaf = ancestor
                .file_name()
                .ok_or_else(|| io::Error::other("Cache directory has no name"))?;
            let (directory, _) =
                super::windows_no_reparse::ensure_directory_relative(previous, leaf)?;
            ordinary_directory(previous)?;
            directory
        } else {
            super::windows_no_reparse::open(
                ancestor,
                true,
                GENERIC_READ.0,
                FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0,
                1,
            )?
        };
        ordinary_directory(&directory)?;
        held.push(directory);
    }
    Ok(held)
}

struct StagedFile {
    file: File,
    published: bool,
}
impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.published {
            if let Err(error) = super::windows_file_moves::remove(&self.file) {
                log::warn!("Could not clean held preview cache staging file: {error}");
            }
        }
    }
}

pub(super) fn write(
    path: &Path,
    temporary: &Path,
    write: &mut dyn FnMut(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    write_with_policy(
        path,
        temporary,
        write,
        super::windows_preview_quota::Policy::default(),
    )
}

fn write_with_policy(
    path: &Path,
    temporary: &Path,
    write: &mut dyn FnMut(&mut File) -> io::Result<()>,
    policy: super::windows_preview_quota::Policy,
) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    let temporary = std::path::absolute(temporary)?;
    if path == temporary || path.parent() != temporary.parent() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Cache staging requires a separate sibling path",
        ));
    }
    let leaf = temporary
        .file_name()
        .ok_or_else(|| io::Error::other("Cache staging has no name"))?;
    // Validate the destination too, before creating directories or staging.
    super::windows_no_reparse::leaf_name(
        path.file_name()
            .ok_or_else(|| io::Error::other("Cache has no name"))?,
    )?;
    super::windows_no_reparse::leaf_name(leaf)?;
    let held = ensure_parents(
        path.parent()
            .ok_or_else(|| io::Error::other("Cache has no parent"))?,
    )?;
    let parent = held
        .last()
        .ok_or_else(|| io::Error::other("Cache has no parent handle"))?;
    let mut staged = StagedFile {
        file: super::windows_no_reparse::create_relative(
            parent,
            leaf,
            false,
            GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0,
            FILE_SHARE_READ.0,
            0x80,
        )?,
        published: false,
    };
    // The created child pins the final directory against reparse installation.
    // All ancestors remain held; publication and cleanup never reopen its name.
    for directory in &held {
        ordinary_directory(directory)?;
    }
    write(&mut staged.file)?;
    staged.file.sync_all()?;
    for directory in &held {
        ordinary_directory(directory)?;
    }
    let destination = path
        .file_name()
        .ok_or_else(|| io::Error::other("Cache has no name"))?;
    let _lease = if super::windows_preview_quota::recognized(destination) {
        Some(super::windows_preview_quota::admit(
            parent,
            destination,
            leaf,
            &staged.file,
            policy,
        )?)
    } else {
        None
    };
    super::windows_file_moves::rename_relative(&staged.file, parent, &path, true)?;
    staged.published = true;
    Ok(())
}

#[cfg(test)]
#[path = "windows_preview_cache/tests/cache.rs"]
mod tests;
