//! An iPhone converts its photos and videos while it gives them, and often fails: the
//! interface then tells how to receive the originals.
use crate::models::error::DEVICE_CONVERSION;
use std::io::{self, ErrorKind};
use std::path::Path;

/// `message`, the failure to copy `source`, with its likely cause on such a device.
pub(super) fn explain(message: String, error: &io::Error, source: &Path) -> String {
    explain_if(message, error, || {
        crate::platform::platform().converts_media(source)
    })
}

fn explain_if(message: String, error: &io::Error, converts: impl FnOnce() -> bool) -> String {
    let explained = matches!(
        error.kind(),
        ErrorKind::NotFound
            | ErrorKind::PermissionDenied
            | ErrorKind::StorageFull
            | ErrorKind::NotConnected
            | ErrorKind::Interrupted
    );
    if explained || !converts() {
        return message;
    }
    format!("{message} ({DEVICE_CONVERSION})")
}

#[cfg(test)]
#[path = "tests/device_conversion.rs"]
mod tests;
