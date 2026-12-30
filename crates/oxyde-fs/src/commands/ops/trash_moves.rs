//! What a rename does not bring back from the trash, and a move does.
use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
use crate::utils::path_text::encode;
use std::path::Path;

/// An item whose place is taken, or lies on another volume. Moved to its folder like any
/// other, it asks what becomes of the item there.
#[derive(Debug, PartialEq, Eq)]
pub struct ItemToMove {
    /// Where the trash keeps it.
    pub content: String,
    /// Its original folder.
    pub folder: String,
    /// What the rename met.
    pub error: String,
}

impl ItemToMove {
    pub(super) fn new(content: &Path, item: &trash::TrashItem, error: String) -> Self {
        Self {
            content: encode(content),
            folder: encode(&item.original_parent),
            error,
        }
    }

    /// Whether `error` came from the item that has the place of `item`.
    pub(super) fn taken(item: &trash::TrashItem, error: &str) -> bool {
        match TrashRestoreFailure::from_message(error) {
            Some(TrashRestoreIssue::Conflict) => true,
            // A folder closed to the user is refused before its names are looked at.
            Some(TrashRestoreIssue::Unavailable) => {
                error.contains("(os error 5)") && item.original_path().symlink_metadata().is_ok()
            }
            _ => false,
        }
    }
}
