//! Reading a file part by part, each a request of its own that nothing cuts short. The
//! streams of the driver ask for the whole file, and giving one up cancels the transfer: after
//! a few of them a Pixel 7 gives no file any more, to any program, until it is plugged in
//! again. Android alone has the request used here, which the driver passes on as it is.
use super::mtp::{handle, PARTIAL_OBJECT};
use super::session::{failure, Session};
use std::io;

/// For the interface: 0.12 s of a Pixel 7, which is how long a listing or a stop waits.
pub(super) const PART: u32 = 4 << 20;
/// For file operations: each part costs its request, so that small ones slow a large file.
pub(super) const COPIED_PART: u32 = 16 << 20;

/// Says nothing of what the device gives: it is gone, or gives another file.
fn passing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotConnected | io::ErrorKind::ResourceBusy
    )
}

impl Session {
    /// `length` bytes of the object `id` from `offset`, fewer at its end only. None when the
    /// device does not give parts, or refused to be open for writing, which this takes.
    pub(super) fn part(
        &mut self,
        id: &str,
        offset: u64,
        length: u32,
    ) -> io::Result<Option<Vec<u8>>> {
        let gives = self.gives_parts && self.is_android();
        let Some(handle) = handle(id).filter(|_| gives) else {
            return Ok(None);
        };
        let parameters = [handle, offset as u32, (offset >> 32) as u32, length];
        match self.request(PARTIAL_OBJECT, &parameters).map_err(failure) {
            Ok(part) => Ok(Some(part)),
            Err(error) if offset == 0 && !passing(&error) => {
                log::warn!("The device gives no part of a file: {error}");
                self.gives_parts = false;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}
