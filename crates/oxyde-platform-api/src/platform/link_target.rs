//! What a link is, as transfers and the history keep it: its target is never followed.

/// A link as its file system records it: the text of a Linux symbolic link, the reparse data
/// of a Windows one (symbolic link, junction, mounted volume, link of WSL or of an
/// application).
#[derive(Clone, Debug)]
pub struct LinkTarget {
    data: Vec<u8>,
    /// The Windows attributes a new link takes, zero elsewhere.
    attributes: u32,
    /// The date a new link takes, when it stands for one that has a date.
    modified: Option<std::time::SystemTime>,
    /// The Windows access entries that close a new link to listing.
    rights: Option<std::sync::Arc<[u8]>>,
}

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;

impl LinkTarget {
    pub fn new(data: Vec<u8>, attributes: u32) -> Self {
        Self {
            data,
            attributes,
            modified: None,
            rights: None,
        }
    }
    /// Gives the links created from it this date, where their volume takes one.
    pub fn dated(self, modified: Option<std::time::SystemTime>) -> Self {
        Self { modified, ..self }
    }
    pub fn modified(&self) -> Option<std::time::SystemTime> {
        self.modified
    }
    /// Closes the links created from it to listing by these entries, where their volume keeps
    /// some. Windows does so for those it keeps for old programs: some lead back to the folder
    /// that holds them.
    pub fn with_rights(self, rights: Option<std::sync::Arc<[u8]>>) -> Self {
        Self { rights, ..self }
    }
    pub fn rights(&self) -> Option<&[u8]> {
        self.rights.as_deref()
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    pub fn attributes(&self) -> u32 {
        self.attributes
    }
    /// Whether Windows takes the link itself for a folder.
    pub fn is_directory(&self) -> bool {
        self.attributes & DIRECTORY != 0
    }
    /// A hidden system link to a folder, such as `My Music` in Documents: Windows keeps
    /// those for the programs written before the folders had their present names, and
    /// Explorer leaves them out of the copies.
    pub fn is_compatibility(&self) -> bool {
        const ALL: u32 = HIDDEN | SYSTEM | DIRECTORY;
        self.attributes & ALL == ALL
    }
}

/// The same kind of link to the same place. The other attributes, the date and
/// the rights may change.
impl PartialEq for LinkTarget {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data && self.is_directory() == other.is_directory()
    }
}
impl Eq for LinkTarget {}

/// What a link or a shortcut created on demand holds, which Redo writes again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewLinkContent {
    /// A symbolic link (Linux).
    Symbolic(LinkTarget),
    /// The bytes of a Windows shortcut, a `.lnk` file.
    Shortcut(std::sync::Arc<[u8]>),
}
