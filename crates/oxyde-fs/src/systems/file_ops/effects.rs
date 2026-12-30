//! What an operation did, as the history keeps it.
use super::{FileOpType, FileOperation};
use crate::models::TransactionDetails;

impl FileOperation {
    /// Its effects on the file system, complete or not.
    pub(super) fn effects(&self) -> TransactionDetails {
        let sources_str: Vec<String> = self
            .sources
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let sources_str = if matches!(self.op_type, FileOpType::Trash) {
            self.deleted_items
                .iter()
                .map(|entry| entry.path.clone())
                .collect()
        } else {
            sources_str
        };
        let target_str = self
            .destination
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());

        TransactionDetails {
            deleted_items: Some(self.deleted_items.clone()),
            created_links: Some(self.created_links.clone()),
            moved_links: Some(self.moved_links.clone()),
            directory_attributes: Some(self.directory_attributes.clone()),
            renamed_dirs: Some(self.renamed_dirs.clone()),
            renamed_item_identity: None,
            moved_directory_identities: Some(
                self.moved_directory_identities
                    .iter()
                    .map(|(path, identity)| (path.to_string_lossy().into_owned(), identity.clone()))
                    .collect(),
            ),
            new_folder_identity: None,
            new_links: Vec::new(),
            pasted_file: None,
            undo_left: Vec::new(),
            moved_file_identities: Some(
                self.moved_file_identities
                    .iter()
                    .map(|(path, identity)| (path.to_string_lossy().into_owned(), identity.clone()))
                    .collect(),
            ),
            copied_directory_identities: Some(
                self.copied_directory_identities
                    .iter()
                    .map(|(path, identity)| (path.to_string_lossy().into_owned(), identity.clone()))
                    .collect(),
            ),
            paths: sources_str,
            target_dir: target_str,
            old_path: None,
            new_path: None,
            created_files: Some(
                self.created_files
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            ),
            created_dirs: Some(
                self.created_dirs
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            ),
            overwritten_files: Some(
                self.overwritten_files
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            ),
            moved_files: Some(
                self.moved_files
                    .iter()
                    .map(|(s, d)| {
                        (
                            s.to_string_lossy().into_owned(),
                            d.to_string_lossy().into_owned(),
                        )
                    })
                    .collect(),
            ),
            trash_metadata_backups: Some(
                self.trash_metadata_backups
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect(),
            ),
            moved_dirs: Some(
                self.moved_dirs
                    .iter()
                    .map(|(s, d)| {
                        (
                            s.to_string_lossy().into_owned(),
                            d.to_string_lossy().into_owned(),
                        )
                    })
                    .collect(),
            ),
            copied_files: Some(
                self.copied_files
                    .iter()
                    .map(|(s, d)| {
                        (
                            s.to_string_lossy().into_owned(),
                            d.to_string_lossy().into_owned(),
                        )
                    })
                    .collect(),
            ),
            copied_file_hashes: Some(
                self.copied_file_hashes
                    .iter()
                    .map(|(path, hash)| (path.to_string_lossy().into_owned(), hash.clone()))
                    .collect(),
            ),
            shared_copies: Some(self.shared_copies.clone()),
            copied_file_identities: Some(
                self.copied_file_identities
                    .iter()
                    .map(|(path, identity)| (path.to_string_lossy().into_owned(), *identity))
                    .collect(),
            ),
        }
    }
}
