#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionType {
    Copy,
    Move,
    Rename,
    Delete,
    NewFolder,
    /// Links or shortcuts created on demand.
    NewLink,
    /// A file written from the image the clipboard held.
    PastedImage,
}

#[derive(Debug, Clone, Default)]
pub struct TransactionDetails {
    pub paths: Vec<String>,
    pub deleted_items: Option<Vec<HistoryDeletedItem>>,
    pub target_dir: Option<String>,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub created_files: Option<Vec<String>>,
    pub created_dirs: Option<Vec<String>>,
    pub overwritten_files: Option<Vec<String>>,
    pub moved_files: Option<Vec<(String, String)>>,
    pub moved_file_identities: Option<Vec<(String, HistoryMoveIdentity)>>,
    pub trash_metadata_backups: Option<Vec<String>>,
    pub renamed_item_identity: Option<HistoryMoveIdentity>,
    pub moved_directory_identities: Option<Vec<(String, HistoryDirectoryIdentity)>>,
    pub moved_dirs: Option<Vec<(String, String)>>,
    pub copied_files: Option<Vec<(String, String)>>,
    pub copied_file_hashes: Option<Vec<(String, String)>>,
    /// Copies without a hash, as they share their source's blocks.
    pub shared_copies: Option<Vec<super::content::SharedCopy>>,
    pub copied_file_identities: Option<Vec<(String, HistoryFileIdentity)>>,
    pub copied_directory_identities: Option<Vec<(String, HistoryDirectoryIdentity)>>,
    pub created_links: Option<Vec<HistoryLink>>,
    pub moved_links: Option<Vec<HistoryLink>>,
    /// The links Windows keeps for old programs that a move removed with their folder, as they
    /// had no place in the destination: `source` and `path` are both where they were. Undo
    /// makes them again; those without an identity are not there.
    pub left_links: Vec<HistoryLink>,
    /// Attributes each folder the transfer created took from its source, for the
    /// folders Undo and Redo recreate. Windows ignores them.
    pub directory_attributes:
        Option<Vec<(std::path::PathBuf, crate::platform::DirectoryAttributes)>>,
    pub renamed_dirs: Option<Vec<HistoryRenamedDirectory>>,
    pub new_folder_identity: Option<HistoryFileIdentity>,
    pub new_links: Vec<NewLink>,
    pub pasted_file: Option<PastedFile>,
    /// What an Undo whose administrator stopped answering left incomplete.
    pub undo_left: Vec<std::sync::Arc<crate::systems::administered_partial::Partial>>,
}

/// A link a transfer created or moved as a link, from `source` to
/// `path`. Undo removes or moves back only that same link with that target;
/// Redo recreates or moves it again from an unchanged source.
#[derive(Debug, Clone)]
pub struct HistoryLink {
    pub source: std::path::PathBuf,
    pub path: std::path::PathBuf,
    pub target: crate::platform::LinkTarget,
    pub identity: HistoryLinkIdentity,
}

/// A link or a shortcut created on demand. Undo removes only that same item, unchanged;
/// Redo creates it again.
#[derive(Debug, Clone)]
pub struct NewLink {
    pub path: std::path::PathBuf,
    pub content: crate::platform::NewLinkContent,
    pub identity: Option<HistoryFileIdentity>,
}

/// A file written from what the clipboard held. Undo removes it only unchanged, and keeps
/// its bytes, which Redo writes again: they are held only while it is undone.
#[derive(Debug, Clone)]
pub struct PastedFile {
    pub path: std::path::PathBuf,
    pub length: u64,
    /// BLAKE3 of the contents.
    pub digest: [u8; 32],
    pub identity: Option<HistoryFileIdentity>,
    pub bytes: Option<std::sync::Arc<[u8]>>,
}

/// A folder a move renamed whole, as Nautilus does, from `source` to `path`. Undo
/// and Redo rename only that same folder, never over an existing name. Its proof is taken
/// again after each: exFAT identifies a folder by where its parent lists it.
#[derive(Debug, Clone)]
pub struct HistoryRenamedDirectory {
    pub source: std::path::PathBuf,
    pub path: std::path::PathBuf,
    pub identity: HistoryDirectoryIdentity,
}

#[derive(Debug, Clone)]
pub struct Transaction {
    pub(crate) batch_rename: Option<std::sync::Arc<[crate::commands::batch_rename::Change]>>,
    pub id: String,
    pub op_type: TransactionType,
    pub details: TransactionDetails,
    pub reach: HistoryReach,
}

/// What Undo and Redo can do with an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryReach {
    #[default]
    UndoAndRedo,
    /// A copy out of an archive: it read a temporary view of the archive, which Redo
    /// could not find again. Or a transfer made as administrator, which Redo does not ask for.
    /// Undone, the entry is dropped.
    UndoOnly,
    /// Another transfer touching an archive, which history does not reverse: the entry
    /// keeps Undo from reaching an older action.
    Barrier,
    /// The same for a transfer that changed a phone or a camera.
    PortableBarrier,
    /// The same for a transfer whose copy, made as administrator, holds a folder that only its
    /// owner may enter: Undo could not check what is in it.
    ClosedBarrier,
}

/// Why the last entry cannot be undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoBlock {
    /// The copy replaced files whose old contents are deliberately not kept.
    Overwrite,
    Archive,
    Portable,
    Closed,
}

impl TransactionDetails {
    /// The links that Undo could not make again.
    pub fn links_left(&self) -> Vec<std::path::PathBuf> {
        let left = self.left_links.iter();
        left.filter(|link| link.identity.snapshot().is_none())
            .map(|link| link.path.clone())
            .collect()
    }
}

impl Transaction {
    pub fn new(op_type: TransactionType, details: TransactionDetails) -> Self {
        Self {
            batch_rename: None,
            id: uuid::Uuid::new_v4().to_string(),
            op_type,
            details,
            reach: HistoryReach::UndoAndRedo,
        }
    }

    pub fn with_reach(mut self, reach: HistoryReach) -> Self {
        self.reach = reach;
        self
    }

    pub fn undo_block(&self) -> Option<UndoBlock> {
        match self.reach {
            HistoryReach::Barrier => return Some(UndoBlock::Archive),
            HistoryReach::PortableBarrier => return Some(UndoBlock::Portable),
            HistoryReach::ClosedBarrier => return Some(UndoBlock::Closed),
            HistoryReach::UndoAndRedo | HistoryReach::UndoOnly => {}
        }
        let overwrote = some(&self.details.overwritten_files);
        let blocked = match self.op_type {
            TransactionType::Copy => overwrote,
            // What was moved goes back; a copy that replaced a file, its source left there,
            // does not.
            TransactionType::Move => overwrote && !self.details.moves_back(),
            _ => false,
        };
        blocked.then_some(UndoBlock::Overwrite)
    }
}

fn some<T>(items: &Option<Vec<T>>) -> bool {
    items.as_ref().is_some_and(|items| !items.is_empty())
}

impl TransactionDetails {
    /// Whether the Undo of a move has anything to take back.
    fn moves_back(&self) -> bool {
        some(&self.moved_files)
            || some(&self.moved_dirs)
            || some(&self.moved_links)
            || some(&self.renamed_dirs)
            || some(&self.created_files)
            || some(&self.created_dirs)
            || some(&self.created_links)
    }
}
pub use oxyde_platform_api::models::transaction::*;
