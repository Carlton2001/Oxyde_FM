//! A folder among Oxyde's own temporary files that no other user looks into, removed with all it
//! holds. A note has the next start remove it after a crash.
use super::staging_journal;
use crate::platform::platform;
use std::io;
use std::path::Path;

pub struct PrivateFolder {
    /// None once removed.
    folder: Option<tempfile::TempDir>,
    note: Option<staging_journal::Entry>,
}

impl PrivateFolder {
    pub fn new(prefix: &str) -> io::Result<Self> {
        let mut named = tempfile::Builder::new();
        named.prefix(prefix);
        #[cfg(unix)]
        named.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let folder = named.tempdir_in(platform().protected_temporary_dir()?)?;
        Ok(Self {
            note: staging_journal::record_private(folder.path()),
            folder: Some(folder),
        })
    }

    pub fn path(&self) -> &Path {
        let folder = self.folder.as_ref();
        folder.expect("only removed at the end").path()
    }
}

impl Drop for PrivateFolder {
    fn drop(&mut self) {
        let Some(folder) = self.folder.take() else {
            return;
        };
        let path = folder.path().to_path_buf();
        let removed = folder.close();
        let gone = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
        if let Err(error) = removed.or_else(|error| gone(&error).then_some(()).ok_or(error)) {
            log::warn!("{} was left: {error}", path.display());
            // The next start tries again.
            if let Some(note) = self.note.take() {
                note.leave();
            }
        }
    }
}

#[cfg(test)]
#[path = "private_folder/tests/folder.rs"]
mod tests;
