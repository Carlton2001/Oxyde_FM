//! What becomes of the files an archive is decoded into, and how far each one is written
//! before its receipt.
use std::fs::File;
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Durability {
    /// The file itself is kept: an extraction, renamed or not, or the open cache. On
    /// Windows it is on its device before the next one starts. Linux file managers leave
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

impl Durability {
    pub(crate) fn settle(self, file: &File) -> io::Result<()> {
        match self {
            #[cfg(target_os = "windows")]
            Self::Kept => file.sync_all(),
            #[cfg(not(target_os = "windows"))]
            Self::Kept => {
                let _ = file;
                Ok(())
            }
            Self::View => crate::platform::platform().write_back_private_file(file),
            Self::Metadata => Ok(()),
        }
    }
}

#[cfg(not(test))]
impl Durability {
    /// What an integration test sees of [`Durability::settle`].
    pub(crate) fn stage(self) -> Option<crate::utils::archive_mutation_test::Stage> {
        use crate::utils::archive_mutation_test::Stage;
        match self {
            Self::Kept => Some(Stage::OutputDurable),
            Self::View => Some(Stage::OutputWrittenBack),
            Self::Metadata => None,
        }
    }
}
