//! What becomes of the files an archive is decoded into, and how far each one is written
//! before its receipt.
use crate::utils::archive_mutation_test::Stage;
use std::fs::File;
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Durability {
    /// The file itself is kept: an extraction, renamed or not, or the open cache. On
    /// Windows it is on its device before it counts as finished. Linux file managers leave
    /// an extraction to the page cache: flushing each file costs seconds per thousand on
    /// Btrfs.
    #[default]
    Kept,
    /// A private view whose bytes are read again, to copy them out or to rebuild the
    /// archive. The copy and the rebuilt archive are written through on their own before
    /// any source goes, and nobody adopts the view after a restart: the device's cache is
    /// not waited for. A deferred write that failed is still reported, or the rebuild
    /// could compress wrong bytes and replace the original with them.
    View,
    /// A private view read for its names, types, sizes and dates only.
    Metadata,
}

/// How a decoded file reaches its device.
pub(crate) trait Output {
    /// Waits for the device, its own cache included.
    fn sync(&self) -> io::Result<()>;
    /// Hands the bytes to the device without waiting for its cache.
    fn write_back(&self) -> io::Result<()>;
}

impl Output for File {
    fn sync(&self) -> io::Result<()> {
        self.sync_all()
    }
    fn write_back(&self) -> io::Result<()> {
        crate::platform::platform().write_back_private_file(self)
    }
}

impl Durability {
    /// What was done to the file, for the integration tests.
    pub(crate) fn settle(self, file: &impl Output) -> io::Result<Option<Stage>> {
        match self {
            Self::Kept if cfg!(target_os = "windows") => {
                file.sync()?;
                Ok(Some(Stage::OutputDurable))
            }
            Self::View => {
                file.write_back()?;
                Ok(Some(Stage::OutputWrittenBack))
            }
            Self::Kept | Self::Metadata => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "output_durability/tests/settling.rs"]
mod tests;
