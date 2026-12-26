//! Phones and cameras reached through their own protocol (MTP): their files have no path a
//! program can open. Paths are those of `oxyde_core::utils::portable_path`.
use crate::models::FileEntry;
use std::io;
use std::sync::atomic::AtomicBool;

/// What the interface reads of a file to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableContent {
    Whole,
    /// Some of it, `Unsupported` by the devices that only give whole files.
    Part {
        offset: u64,
        length: u64,
    },
    /// The small picture the device keeps of a photo or a video, when it has one.
    Thumbnail,
}

/// A file to create on a device.
pub struct NewPortableFile<'a> {
    pub folder: &'a str,
    pub name: &'a str,
    /// Exactly what will be sent: the device is told beforehand.
    pub size: u64,
    /// Unix milliseconds. Many devices, Android's among them, keep the date of the copy.
    pub modified: Option<u64>,
}

/// A device open for the thread that opened it, apart from the listings of the interface.
/// Its calls block. A device that no longer answers gives `NotConnected`.
pub trait PortableSession {
    /// The entries of `folder`, read again. Setting `cancel` gives up (`Interrupted`).
    fn list(&mut self, folder: &str, cancel: &AtomicBool) -> io::Result<Vec<FileEntry>>;
    /// The entry at `path`, `NotFound` without one. Its folder is read once per session,
    /// then follows what the session changes.
    fn entry(&mut self, path: &str) -> io::Result<FileEntry>;
    /// Reads the file `path` whole, piece by piece. An error of `receive` stops it and is
    /// returned. `receive` is given nothing while the device cannot answer yet, and may then
    /// wait; it answers `WouldBlock` to a piece it cannot take for a while. Unless the device
    /// gives a file by parts, `WouldBlock` is then returned, the device free to answer others,
    /// and the file is to be read again.
    fn read(
        &mut self,
        path: &str,
        receive: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()>;
    /// Creates a file, `AlreadyExists` when its name is taken. `send` fills the buffer and
    /// returns how much, 0 at the end; its error, or a wrong size, leaves no file.
    fn write(
        &mut self,
        file: &NewPortableFile<'_>,
        send: &mut dyn FnMut(&mut [u8]) -> io::Result<usize>,
    ) -> io::Result<()>;
    /// Creates a folder, `AlreadyExists` when its name is taken.
    fn create_folder(&mut self, folder: &str, name: &str) -> io::Result<()>;
    /// Renames in place, `AlreadyExists` when `name` is taken.
    fn rename(&mut self, path: &str, name: &str) -> io::Result<()>;
    /// Moves into `folder` without transferring anything, `Unsupported` by many devices.
    fn relocate(&mut self, path: &str, folder: &str) -> io::Result<()>;
    /// Removes a file, or a folder with all it holds. No trash on a device.
    fn remove(&mut self, path: &str) -> io::Result<()>;
    /// The space left on the storage holding `path`, when the device tells.
    fn free_bytes(&mut self, path: &str) -> io::Result<Option<u64>>;
}
