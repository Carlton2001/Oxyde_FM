//! What an operation did, as the history keeps it.
use super::{FileOpType, FileOperation};
use crate::models::TransactionDetails;
use crate::utils::path_text::encode;
use std::mem::take;
use std::path::{Path, PathBuf};

/// `encode`, without a copy of a path that is text.
fn text(path: PathBuf) -> String {
    path.into_os_string()
        .into_string()
        .unwrap_or_else(|path| encode(Path::new(&path)))
}

fn texts(paths: Vec<PathBuf>) -> Vec<String> {
    paths.into_iter().map(text).collect()
}

fn pairs(paths: Vec<(PathBuf, PathBuf)>) -> Vec<(String, String)> {
    let paths = paths.into_iter();
    paths.map(|(from, to)| (text(from), text(to))).collect()
}

fn named<T>(items: Vec<(PathBuf, T)>) -> Vec<(String, T)> {
    let items = items.into_iter();
    items.map(|(path, item)| (text(path), item)).collect()
}

impl FileOperation {
    /// Its effects on the file system, complete or not. It keeps none of them: nothing else
    /// reads them once it has ended, and they may be those of hundreds of thousands of files.
    pub(super) fn take_effects(&mut self) -> TransactionDetails {
        let deleted_items = take(&mut self.deleted_items);
        let paths = if matches!(self.op_type, FileOpType::Trash) {
            deleted_items
                .iter()
                .map(|entry| entry.path.clone())
                .collect()
        } else {
            self.sources.iter().map(|path| encode(path)).collect()
        };
        TransactionDetails {
            deleted_items: Some(deleted_items),
            created_links: Some(take(&mut self.created_links)),
            moved_links: Some(take(&mut self.moved_links)),
            left_links: take(&mut self.left_links),
            directory_attributes: Some(take(&mut self.directory_attributes)),
            renamed_dirs: Some(take(&mut self.renamed_dirs)),
            renamed_item_identity: None,
            moved_directory_identities: Some(named(take(&mut self.moved_directory_identities))),
            new_folder_identity: None,
            new_links: Vec::new(),
            pasted_file: None,
            undo_left: Vec::new(),
            moved_file_identities: Some(named(take(&mut self.moved_file_identities))),
            copied_directory_identities: Some(named(take(&mut self.copied_directory_identities))),
            paths,
            target_dir: self.destination.as_ref().map(|path| encode(path)),
            old_path: None,
            new_path: None,
            created_files: Some(texts(take(&mut self.created_files))),
            created_dirs: Some(texts(take(&mut self.created_dirs))),
            overwritten_files: Some(texts(take(&mut self.overwritten_files))),
            moved_files: Some(pairs(take(&mut self.moved_files))),
            trash_metadata_backups: Some(texts(take(&mut self.trash_metadata_backups))),
            moved_dirs: Some(pairs(take(&mut self.moved_dirs))),
            copied_files: Some(pairs(take(&mut self.copied_files))),
            copied_file_hashes: Some(named(take(&mut self.copied_file_hashes))),
            shared_copies: Some(take(&mut self.shared_copies)),
            copied_file_identities: Some(named(take(&mut self.copied_file_identities))),
        }
    }
}
