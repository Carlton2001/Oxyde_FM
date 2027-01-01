use std::fmt;

/// A permanent deletion that would enter another file system or a mount (bind mount,
/// subvolume) inside the selection: refused, the other side kept.
#[derive(Debug)]
pub struct MountNotEntered {
    pub path: String,
}
impl fmt::Display for MountNotEntered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Mount not entered: {}", self.path)
    }
}
impl std::error::Error for MountNotEntered {}
impl MountNotEntered {
    pub fn from_message(message: &str) -> Option<&str> {
        message
            .split_once("Mount not entered: ")
            .map(|(_, path)| path)
    }
}

/// The file system cannot rename without replacing an entry that takes the name
/// meanwhile (NFS, most FUSE servers): batches refuse that risk.
#[derive(Debug)]
pub struct ExclusiveRenameUnavailable;
impl fmt::Display for ExclusiveRenameUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Exclusive rename unavailable on this file system")
    }
}
impl std::error::Error for ExclusiveRenameUnavailable {}
impl ExclusiveRenameUnavailable {
    pub fn from_message(message: &str) -> bool {
        message.contains("Exclusive rename unavailable on this file system")
    }
}

/// A rename changing only the case, on a file system that sees both names as one.
#[derive(Debug)]
pub struct CaseOnlyRenameIgnored;
impl fmt::Display for CaseOnlyRenameIgnored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Case-only rename ignored by this file system")
    }
}
impl std::error::Error for CaseOnlyRenameIgnored {}
impl CaseOnlyRenameIgnored {
    pub fn from_message(message: &str) -> bool {
        message.contains("Case-only rename ignored by this file system")
    }
}

/// A listing given up on a server that did not answer in time; the read is left behind.
#[derive(Debug)]
pub struct ServerNoAnswer {
    pub path: String,
}
impl fmt::Display for ServerNoAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Server did not answer: {}", self.path)
    }
}
impl std::error::Error for ServerNoAnswer {}
impl ServerNoAnswer {
    pub fn from_message(message: &str) -> bool {
        message.contains("Server did not answer: ")
    }
}

/// A link that no archive can store: a mounted volume, a command of the Windows Store, a
/// target that is no text. Refused before anything is written.
#[derive(Debug)]
pub struct ArchiveLinkRefusal {
    pub path: String,
}
impl fmt::Display for ArchiveLinkRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Archive link refused: {}", self.path)
    }
}
impl std::error::Error for ArchiveLinkRefusal {}
impl ArchiveLinkRefusal {
    pub fn error(path: &std::path::Path) -> std::io::Error {
        std::io::Error::other(Self {
            path: path.to_string_lossy().into_owned(),
        })
    }
    /// The same for a member of an archive that another format cannot hold.
    pub fn named(path: &str) -> std::io::Error {
        std::io::Error::other(Self { path: path.into() })
    }
    pub fn from_message(message: &str) -> Option<&str> {
        message
            .split_once("Archive link refused: ")
            .map(|(_, path)| path)
    }
}

/// An archive that holds a special file, a link without a usable target or two members of one
/// name, which a rebuild would lose: refused before anything is written.
#[derive(Debug)]
pub struct ArchiveHoldsLinks {
    /// The first one, in the archive.
    pub path: String,
}
impl fmt::Display for ArchiveHoldsLinks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", Self::MARKER, self.path)
    }
}
impl std::error::Error for ArchiveHoldsLinks {}
impl ArchiveHoldsLinks {
    const MARKER: &str = "Archive not changed, it would lose: ";
    pub fn from_message(message: &str) -> Option<&str> {
        message.split_once(Self::MARKER).map(|(_, path)| path)
    }
}

/// A link of an archive opened as the file it leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveLinkIssue {
    /// Outside the archive, nowhere, or in circles.
    Broken,
    /// To a folder, which is shown rather than opened.
    Folder,
    /// Not a link: a pipe, a socket or a device.
    Special,
}
impl ArchiveLinkIssue {
    const ALL: [(Self, &str); 3] = [
        (Self::Broken, "Archive link leads nowhere"),
        (Self::Folder, "Archive link leads to a folder"),
        (Self::Special, "Archive item holds no file"),
    ];
    pub fn from_message(message: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|(_, text)| message.contains(text))
            .map(|(issue, _)| issue)
    }
}
impl fmt::Display for ArchiveLinkIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = Self::ALL.iter().find(|(issue, _)| issue == self);
        f.write_str(text.map_or("", |(_, text)| text))
    }
}
impl std::error::Error for ArchiveLinkIssue {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashRestoreIssue {
    Ambiguous,
    Changed,
    Conflict,
    Unavailable,
    /// It is back, but not with all the rights its folder gives.
    Rights,
}
#[derive(Clone, Debug)]
pub struct TrashRestoreFailure {
    pub issue: TrashRestoreIssue,
    pub path: String,
    pub detail: String,
}
impl fmt::Display for TrashRestoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let issue = match self.issue {
            TrashRestoreIssue::Ambiguous => "ambiguous",
            TrashRestoreIssue::Changed => "changed",
            TrashRestoreIssue::Conflict => "conflict",
            TrashRestoreIssue::Unavailable => "unavailable",
            TrashRestoreIssue::Rights => "rights",
        };
        write!(f, "Trash restore [{issue}]: {}: {}", self.path, self.detail)
    }
}
impl std::error::Error for TrashRestoreFailure {}
impl TrashRestoreFailure {
    pub fn from_message(message: &str) -> Option<TrashRestoreIssue> {
        let (_, value) = message.split_once("Trash restore [")?;
        let (issue, _) = value.split_once("]: ")?;
        match issue {
            "ambiguous" => Some(TrashRestoreIssue::Ambiguous),
            "changed" => Some(TrashRestoreIssue::Changed),
            "conflict" => Some(TrashRestoreIssue::Conflict),
            "unavailable" => Some(TrashRestoreIssue::Unavailable),
            "rights" => Some(TrashRestoreIssue::Rights),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HistoryDeleteFailure {
    pub changed: bool,
    pub path: String,
}
impl fmt::Display for HistoryDeleteFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Delete history [{}]: {}",
            if self.changed {
                "changed"
            } else {
                "unverified"
            },
            self.path
        )
    }
}
impl std::error::Error for HistoryDeleteFailure {}
impl HistoryDeleteFailure {
    pub fn from_message(message: &str) -> Option<bool> {
        let (_, cause) = message.split_once("Delete history [")?;
        match cause.split_once("]: ")?.0 {
            "changed" => Some(true),
            "unverified" => Some(false),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShellDeleteFailure {
    pub completed: bool,
    pub path: String,
    pub detail: String,
}
impl fmt::Display for ShellDeleteFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Shell deletion [{}]: {}: {}",
            if self.completed {
                "completed"
            } else {
                "unconfirmed"
            },
            self.path,
            self.detail
        )
    }
}
impl std::error::Error for ShellDeleteFailure {}
/// Message of the copy step that refuses to replace a link, a folder or another item that
/// is not a regular file; the interface recognizes it to translate it.
pub const COPY_TARGET_NOT_REPLACEABLE: &str = "Copy target is not an ordinary file";
/// A copy that does not hold the content of its source, which nothing wrote meanwhile: a
/// memory or device failure. The copy is removed.
pub const COPY_DIFFERS_FROM_SOURCE: &str = "The copy differs from its source";
/// The copy of a moved file was renamed or removed before its source could go: the source
/// stays.
pub const MOVED_COPY_GONE: &str = "The copy is no longer at its destination";
/// A moved file was written or replaced after its copy: it stays, with what the copy lacks.
pub const MOVED_SOURCE_CHANGED: &str = "Copied move source changed";
/// A transfer into one of its own sources, refused before any write.
pub const DESTINATION_INSIDE_SOURCE: &str = "is inside source";
/// A name was taken since the user answered about the others: they have to be asked again,
/// before any write.
pub const DESTINATION_CHANGED: &str =
    "Destination changed while the operation was waiting; retry the transfer to resolve new conflicts";
/// Two selected sources where one contains the other, refused before any write.
pub const OVERLAPPING_SOURCES: &str = "Overlapping source paths are not supported";
/// A volume that gives its files no identity, outside the network volumes identified by
/// path (WebDAV): operations cannot be checked there.
pub const FILE_IDENTITY_UNAVAILABLE: &str = "Filesystem did not provide a stable file identity";
/// A phone or a camera unplugged, locked or switched to another USB mode meanwhile.
pub const PORTABLE_DEVICE_GONE: &str = "The portable device no longer answers";
/// A file that an iPhone did not give, perhaps for lack of converting it.
pub const DEVICE_CONVERSION: &str = "The device converts its photos and videos";
/// A transfer between an archive and a portable device, refused before any write.
pub const PORTABLE_ARCHIVE_TRANSFER: &str =
    "No direct transfer between an archive and a portable device";
/// A symbolic link sent to a portable device, refused before any write.
pub const PORTABLE_HOLDS_NO_LINK: &str = "A portable device holds no link";
/// An archive marked read-only, refused before anything is rebuilt: a rebuilt archive is a
/// new file, which would replace it without its mark.
pub const ARCHIVE_READ_ONLY: &str = "The archive file is marked read-only";
/// A destination whose volume records no link, such as FAT.
pub const LINKS_NOT_HELD: &str = "The destination volume holds no link";
/// A member whose stored data is damaged: the other ones may still be read.
pub const MEMBER_DAMAGED: &str = "The data of this member is damaged";
/// Windows keeps the creation of symbolic links for administrators and the developer mode.
pub const LINK_RIGHT_MISSING: &str = "Windows refuses to create symbolic links";
/// An item its folder lists but that cannot be opened by its name, so not deleted: seen
/// from Windows, a WSL link whose target is missing.
pub const ITEM_LISTED_BUT_UNREACHABLE: &str = "the item is still listed but cannot be opened";
/// A name ending with a dot or a space, which the Windows Shell would read as its twin.
pub const SHELL_NAME_UNADDRESSABLE: &str =
    "The Windows Shell cannot address a name ending with a dot or a space";

/// Another application keeps the clipboard open.
pub const CLIPBOARD_BUSY: &str = "The clipboard is held by another application";
/// Files only the system's own Paste can write, which reaches no phone by Oxyde's path.
pub const PASTE_UNREADABLE_FOR_PHONE: &str = "These files cannot be pasted to a phone";

/// An item recycled as administrator that is not found in the user's own bin.
pub const NOT_IN_USERS_BIN: &str = "Not found in the Recycle Bin of the user";

/// Why Windows refused an item, recognized from the HRESULT in its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellDeleteCause {
    InUse,
    AccessDenied,
    /// Windows could not recycle the item: kept when refused or declined, destroyed
    /// when the failure still reports a completed deletion.
    NotRecyclable,
    /// It went, but the user's bin does not hold it (`NOT_IN_USERS_BIN`).
    NotInBin,
}

impl ShellDeleteFailure {
    pub fn cause(message: &str) -> Option<ShellDeleteCause> {
        if message.contains(NOT_IN_USERS_BIN) {
            return Some(ShellDeleteCause::NotInBin);
        }
        let codes = message.match_indices("(0x").filter_map(|(at, _)| {
            message
                .get(at + 3..at + 11)
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        });
        // As the standard library words a Win32 error.
        let system = message.split("(os error ").skip(1).filter_map(|rest| {
            let code: u32 = rest.split_once(')')?.0.parse().ok()?;
            Some(0x8007_0000 | code)
        });
        for code in codes.chain(system) {
            match code {
                // COPYENGINE_E_SHARING_VIOLATION_SRC/DEST, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
                0x8027_0027 | 0x8027_0028 | 0x8007_0020 | 0x8007_0021 => {
                    return Some(ShellDeleteCause::InUse)
                }
                // COPYENGINE_E_REQUIRES_ELEVATION, COPYENGINE_E_ACCESS_DENIED_SRC/DEST, E_ACCESSDENIED.
                0x8027_0002 | 0x8027_0021 | 0x8027_0022 | 0x8007_0005 => {
                    return Some(ShellDeleteCause::AccessDenied)
                }
                // COPYENGINE_E_RECYCLE_*, and COPYENGINE_S_USER_IGNORED: with confirmations
                // off, the only question Windows asks is whether to destroy what it cannot recycle.
                0x8027_0035..=0x8027_003A | 0x0027_0005 => {
                    return Some(ShellDeleteCause::NotRecyclable)
                }
                _ => {}
            }
        }
        None
    }
    pub fn from_message(message: &str) -> Option<bool> {
        let (_, cause) = message.split_once("Shell deletion [")?;
        match cause.split_once("]: ")?.0 {
            "completed" => Some(true),
            "unconfirmed" => Some(false),
            _ => None,
        }
    }
}

/// A deletion the system refused for lack of rights, such as EACCES or EPERM on Linux.
#[derive(Clone, Debug)]
pub struct DeleteAccessDenied {
    pub path: String,
}
impl fmt::Display for DeleteAccessDenied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Delete refused [access denied]: {}", self.path)
    }
}
impl std::error::Error for DeleteAccessDenied {}
impl DeleteAccessDenied {
    pub fn from_message(message: &str) -> bool {
        message.contains("Delete refused [access denied]: ")
    }
}

/// Summary of a deletion that kept going after some items were refused.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeleteBatchFailure {
    pub failed: usize,
    /// Items selected. None when some of those left were inside them: they were not counted.
    pub total: Option<usize>,
    /// The volume left or refused the rest: more stays than was counted.
    #[serde(default)]
    pub unfinished: bool,
    /// Below the folder holding the selection. Fewer than `failed` when there are many.
    pub names: Vec<String>,
    /// Why the first one stays.
    pub first: String,
}
impl fmt::Display for DeleteBatchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            Self::MARKER,
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}
impl std::error::Error for DeleteBatchFailure {}
impl DeleteBatchFailure {
    const MARKER: &str = "Items not deleted: ";
    /// Names kept for the interface; the items beyond are counted.
    pub const NAMED: usize = 200;

    /// Single selections keep their precise error; larger ones get a summary.
    pub fn summarize(
        total: usize,
        failures: Vec<(std::path::PathBuf, String)>,
    ) -> Result<(), String> {
        let Some((_, first)) = failures.first() else {
            return Ok(());
        };
        if total <= 1 {
            return Err(first.clone());
        }
        let name = |(path, _): &(std::path::PathBuf, String)| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().into_owned()
        };
        Err(Self {
            failed: failures.len(),
            total: Some(total),
            unfinished: false,
            names: failures.iter().take(Self::NAMED).map(name).collect(),
            first: first.clone(),
        }
        .to_string())
    }
    pub fn from_message(message: &str) -> Option<Self> {
        serde_json::from_str(message.strip_prefix(Self::MARKER)?).ok()
    }
}

/// Summary of a transfer that went on without some of its items: the files a phone or a
/// camera did not give, or those the user skipped once they failed. Also of one that took all
/// of them from a damaged archive.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FilesNotGiven {
    pub failed: usize,
    /// Files of the transfer.
    pub total: usize,
    /// The user skipped some, which may be folders.
    #[serde(default)]
    pub skipped: bool,
    /// Below the folder holding the selection. Fewer than `failed` when there are many.
    pub names: Vec<String>,
    /// Why the first one is missing.
    pub first: String,
    /// Among `failed`, the links and special files of an archive, by cause.
    #[serde(default)]
    pub archived: Vec<(MemberLeft, usize)>,
    /// What came out of an archive is there, and nothing proves it (`ArchiveUnverified`).
    /// Alone, `failed` is 0.
    #[serde(default)]
    pub unverified: bool,
}

/// Why a link or a special file of an archive was not created.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum MemberLeft {
    /// It leads, or could lead, outside the folder extracted.
    Outside,
    /// Its target is missing or in no usable text.
    Unreadable,
    /// A hard link to a file the archive does not hold.
    NoOriginal,
    /// The archive holds another item of that name.
    NameTaken,
    /// Windows refuses symbolic links to this account.
    RightMissing,
    /// The volume holds none.
    NotHeld,
    /// The volume takes no target, or no name, that long.
    TooLong,
    /// A pipe, a socket or a device.
    Special,
    /// A link of the disk that no extraction would create again: it does not move into an
    /// archive.
    NoReturn,
    /// Only an administrator may write there, and Windows lets none create links for Oxyde.
    Protected,
    /// Its data cannot be read whole.
    Damaged,
}
impl MemberLeft {
    /// Why the system did not create a link. None when nothing explains `error`.
    pub fn for_link(error: &std::io::Error) -> Option<Self> {
        match error.kind() {
            std::io::ErrorKind::AlreadyExists => return Some(Self::NameTaken),
            std::io::ErrorKind::InvalidFilename => return Some(Self::TooLong),
            _ => {}
        }
        let text = error.to_string();
        if text.contains(LINK_RIGHT_MISSING) {
            Some(Self::RightMissing)
        } else {
            text.contains(LINKS_NOT_HELD).then_some(Self::NotHeld)
        }
    }
    /// Whether every other link would be refused too.
    pub fn holds_for_all(self) -> bool {
        matches!(self, Self::RightMissing | Self::NotHeld | Self::Protected)
    }
}
impl FilesNotGiven {
    /// Names listed for the interface; the items beyond are counted.
    pub const NAMED: usize = 200;
    const MARKER: &str = "Files not given: ";
    /// All of the `total` files are there, from a damaged archive that does not prove them.
    pub fn only_unverified(total: usize) -> Self {
        Self {
            failed: 0,
            total,
            skipped: false,
            names: Vec::new(),
            first: String::new(),
            archived: Vec::new(),
            unverified: true,
        }
    }
    /// Whether `message` is such a summary: the transfer went to its end.
    pub fn reported_by(message: &str) -> bool {
        message.starts_with(Self::MARKER)
    }
    pub fn from_message(message: &str) -> Option<Self> {
        serde_json::from_str(message.strip_prefix(Self::MARKER)?).ok()
    }
}
impl fmt::Display for FilesNotGiven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            Self::MARKER,
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}
impl std::error::Error for FilesNotGiven {}

/// A deletion from the results of a search for duplicates, refused because of what it would
/// leave.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LastCopyRefusal {
    /// Files that would be left without a copy.
    LastCopies(Vec<String>),
    /// A disk did not say in time what would be left.
    NoAnswer,
}
impl LastCopyRefusal {
    const MARKER: &str = "Last copies kept: ";
    pub fn from_message(message: &str) -> Option<Self> {
        serde_json::from_str(message.strip_prefix(Self::MARKER)?).ok()
    }
}
impl fmt::Display for LastCopyRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            Self::MARKER,
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}
impl std::error::Error for LastCopyRefusal {}

/// A volume without the room a transfer needs, told before its first effect when the
/// volume says so, or once it is full.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotEnoughSpace {
    /// A folder of the volume.
    pub folder: String,
    /// Where the volume is mounted, when it is known.
    pub mount: Option<String>,
    /// None when they do not explain it: a quota, a volume that compresses.
    pub amounts: Option<SpaceAmounts>,
}
/// Bytes a transfer still writes on a volume, and those it has left: always too few.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SpaceAmounts {
    pub needed: u64,
    pub free: u64,
    /// What other operations still write there.
    #[serde(default)]
    pub promised: u64,
}
impl SpaceAmounts {
    pub fn missing(self) -> u64 {
        let needed = self.needed.saturating_add(self.promised);
        needed.saturating_sub(self.free)
    }
}
impl NotEnoughSpace {
    const MARKER: &str = "Not enough space: ";
    pub fn new(folder: &std::path::Path, needed: u64, free: u64) -> Self {
        Self::beside(folder, needed, free, 0)
    }
    /// Where other operations still write the bytes `promised`.
    pub fn beside(folder: &std::path::Path, needed: u64, free: u64, promised: u64) -> Self {
        let amounts = SpaceAmounts {
            needed,
            free,
            promised,
        };
        Self {
            folder: folder.to_string_lossy().into_owned(),
            mount: None,
            amounts: (amounts.missing() > 0).then_some(amounts),
        }
    }
    pub fn mounted(mut self, mount: Option<&std::path::Path>) -> Self {
        self.mount = mount.map(|mount| mount.to_string_lossy().into_owned());
        self
    }
    /// What follows the report, such as what else went wrong, is ignored.
    pub fn from_message(message: &str) -> Option<Self> {
        let report = message.strip_prefix(Self::MARKER)?;
        let mut values = serde_json::Deserializer::from_str(report).into_iter();
        values.next()?.ok()
    }
}
impl fmt::Display for NotEnoughSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            Self::MARKER,
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}
impl std::error::Error for NotEnoughSpace {}

/// Selected Recycle Bin items that were restored or purged by someone else meanwhile.
#[derive(Clone, Debug)]
pub struct TrashSelectionUnavailable {
    pub count: usize,
}
impl fmt::Display for TrashSelectionUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} selected item(s) are no longer in the Recycle Bin and were not purged",
            self.count
        )
    }
}
impl std::error::Error for TrashSelectionUnavailable {}
impl TrashSelectionUnavailable {
    pub fn from_message(message: &str) -> Option<usize> {
        let end = message
            .find(" selected item(s) are no longer in the Recycle Bin and were not purged")?;
        let digits = message[..end]
            .rsplit(|c: char| !c.is_ascii_digit())
            .next()?;
        digits.parse().ok()
    }
}

/// Stable cause retained through string-based file-operation status.
#[derive(Clone, Debug)]
pub struct SourceSelectionFailure {
    pub changed: bool,
    /// A special item met as it is, not replaced (FIFO, socket, device, unknown kind of
    /// link on Windows): transfers do not reproduce those. Implies `changed`.
    pub special: bool,
    pub path: String,
}
impl fmt::Display for SourceSelectionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Source selection [{}]: {}",
            if self.special {
                "special"
            } else if self.changed {
                "changed"
            } else {
                "unverified"
            },
            self.path
        )
    }
}
impl std::error::Error for SourceSelectionFailure {}
impl SourceSelectionFailure {
    pub fn changed(path: &std::path::Path) -> std::io::Error {
        Self::error(path, true)
    }
    pub fn unverified(path: &std::path::Path) -> std::io::Error {
        Self::error(path, false)
    }
    pub fn special(path: &std::path::Path) -> std::io::Error {
        std::io::Error::other(Self {
            changed: true,
            special: true,
            path: path.to_string_lossy().into_owned(),
        })
    }
    fn error(path: &std::path::Path, changed: bool) -> std::io::Error {
        std::io::Error::other(Self {
            changed,
            special: false,
            path: path.to_string_lossy().into_owned(),
        })
    }
    /// The path of a special item refused as a source.
    pub fn special_path(message: &str) -> Option<&str> {
        message
            .split_once("Source selection [special]: ")
            .map(|(_, path)| path)
    }
    pub fn from_message(message: &str) -> Option<bool> {
        let (_, value) = message.split_once("Source selection [")?;
        if value.starts_with("changed]: ") || value.starts_with("special]: ") {
            Some(true)
        } else if value.starts_with("unverified]: ") {
            Some(false)
        } else {
            None
        }
    }
}

/// A name that is not UTF-8 reached an operation that would rebuild it from text.
/// The operation is refused before any effect; renaming the item fixes it.
#[derive(Clone, Debug)]
pub struct UnrepresentablePathFailure {
    /// Shown with U+FFFD in place of each invalid byte.
    pub path: String,
}
impl fmt::Display for UnrepresentablePathFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unrepresentable path [{}]", self.path)
    }
}
impl std::error::Error for UnrepresentablePathFailure {}
impl UnrepresentablePathFailure {
    /// Refuses the first path holding a name that is not UTF-8.
    pub fn check<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), Self> {
        match paths
            .into_iter()
            .find(|path| crate::utils::path_text::is_encoded(path))
        {
            Some(path) => Err(Self {
                path: crate::utils::path_text::display(path),
            }),
            None => Ok(()),
        }
    }
    pub fn from_message(message: &str) -> Option<String> {
        let (_, value) = message.split_once("Unrepresentable path [")?;
        Some(value.rsplit_once(']')?.0.to_owned())
    }
}

/// An item whose name an archive does not take as it is (`archive_security::refused_name`).
#[derive(Clone, Debug)]
pub struct MemberNameFailure {
    pub path: String,
}
impl fmt::Display for MemberNameFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name not held by archives [{}]", self.path)
    }
}
impl std::error::Error for MemberNameFailure {}
impl MemberNameFailure {
    pub fn from_message(message: &str) -> Option<String> {
        let (_, value) = message.split_once("Name not held by archives [")?;
        Some(value.rsplit_once(']')?.0.to_owned())
    }
}

#[derive(Clone, Debug)]
pub struct HistoryUndoRecoveryFailure {
    pub locations: String,
    pub technical_detail: String,
}
impl fmt::Display for HistoryUndoRecoveryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.technical_detail)
    }
}
impl std::error::Error for HistoryUndoRecoveryFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryMoveIssue {
    Changed,
    Conflict,
    Unverified,
    Incomplete,
}
#[derive(Clone, Debug)]
pub struct HistoryMoveFailure {
    pub issue: HistoryMoveIssue,
    pub detail: String,
}
impl fmt::Display for HistoryMoveFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Move history {:?}: {}", self.issue, self.detail)
    }
}
impl std::error::Error for HistoryMoveFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewFolderHistoryIssue {
    Changed,
    Unverified,
    NotEmpty,
    Missing,
    Conflict,
    ParentMissing,
}

#[derive(Clone, Debug)]
pub struct NewFolderHistoryFailure {
    pub issue: NewFolderHistoryIssue,
    pub path: String,
}
impl fmt::Display for NewFolderHistoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "New-folder history {:?}: {}", self.issue, self.path)
    }
}
impl std::error::Error for NewFolderHistoryFailure {}

/// Why the Undo or the Redo of a link or a shortcut stopped.
#[derive(Clone, Debug)]
pub struct LinkHistoryFailure {
    pub issue: NewFolderHistoryIssue,
    pub path: String,
}
impl fmt::Display for LinkHistoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Link history {:?}: {}", self.issue, self.path)
    }
}
impl std::error::Error for LinkHistoryFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryIdentityIssue {
    Changed,
    Unverified,
}

#[derive(Clone, Debug)]
pub struct HistoryRenameFailure {
    pub issue: HistoryIdentityIssue,
    pub path: String,
}
impl fmt::Display for HistoryRenameFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rename history {:?}: {}", self.issue, self.path)
    }
}
impl std::error::Error for HistoryRenameFailure {}

#[derive(Clone, Debug)]
pub struct HistoryIdentityFailure {
    pub issue: HistoryIdentityIssue,
    pub path: String,
}
impl fmt::Display for HistoryIdentityFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self.issue {
            HistoryIdentityIssue::Changed => "History file identity changed; replacement preserved",
            HistoryIdentityIssue::Unverified => "Copy history has no verified file identity",
        };
        write!(f, "{reason}: {}", self.path)
    }
}
impl std::error::Error for HistoryIdentityFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryCopyIssue {
    SourceChanged,
    Unverified,
    /// Undo would remove the last one: the source is gone.
    OnlyCopy,
}

#[derive(Clone, Debug)]
pub struct HistoryCopyFailure {
    pub issue: HistoryCopyIssue,
    pub path: String,
}
impl fmt::Display for HistoryCopyFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self.issue {
            HistoryCopyIssue::SourceChanged => "Redo copy source changed since the operation",
            HistoryCopyIssue::Unverified => "Redo copy journal has no verified hash for source",
            HistoryCopyIssue::OnlyCopy => "The source is gone, this copy is the last one",
        };
        write!(f, "{reason}: {}", self.path)
    }
}
impl std::error::Error for HistoryCopyFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveCacheIssue {
    Full,
    Busy,
    Unavailable,
}

impl fmt::Display for ArchiveCacheIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "Archive cache capacity is occupied by protected entries",
            Self::Busy => "Archive cache preparation is still busy",
            Self::Unavailable => "Archive cache could not be prepared",
        })
    }
}
impl std::error::Error for ArchiveCacheIssue {}

#[derive(Debug)]
pub struct ArchiveSourceConflict;
impl ArchiveSourceConflict {
    pub const MARKER: &str = "[archive-source-conflict]";
    const MESSAGE: &str =
        "Archive changed during the operation; original preserved [archive-source-conflict]";
    pub fn from_message(message: &str) -> bool {
        message.contains(Self::MESSAGE)
    }
}
impl fmt::Display for ArchiveSourceConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(Self::MESSAGE)
    }
}
impl std::error::Error for ArchiveSourceConflict {}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveRecoveryFailure {
    pub completed: bool,
    pub locations: Vec<String>,
    pub omitted: u64,
    pub cause: String,
}
impl ArchiveRecoveryFailure {
    pub const MARKER: &str = "Archive recovery [archive-recovery]: ";
    /// The report is the occurrence whose JSON runs to the end of the message: a name
    /// quoted before it may repeat the marker.
    pub fn from_message(message: &str) -> Option<Self> {
        message
            .match_indices(Self::MARKER)
            .find_map(|(at, _)| Self::parse(&message[at + Self::MARKER.len()..]))
    }
    fn parse(value: &str) -> Option<Self> {
        if value.len() > 2 * 1024 * 1024 {
            return None;
        }
        let result: Self = serde_json::from_str(value).ok()?;
        if result.locations.is_empty()
            || result.locations.len() > 8
            || result.locations.iter().map(String::len).sum::<usize>() > 256 * 1024
            || result.cause.len() > 16 * 1024
        {
            return None;
        }
        Some(result)
    }
}
impl fmt::Display for ArchiveRecoveryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            Self::MARKER,
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}
impl std::error::Error for ArchiveRecoveryFailure {}
impl From<ArchiveRecoveryFailure> for String {
    fn from(value: ArchiveRecoveryFailure) -> Self {
        value.to_string()
    }
}
impl From<ArchiveRecoveryFailure> for std::io::Error {
    fn from(value: ArchiveRecoveryFailure) -> Self {
        Self::other(value)
    }
}
impl From<ArchiveRecoveryFailure> for CommandError {
    fn from(value: ArchiveRecoveryFailure) -> Self {
        Self::ArchiveError(value.to_string())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ArchiveProcessingFailure;
impl ArchiveProcessingFailure {
    pub const MARKER: &str = "Archive processing failed [archive-worker-failed]";
    pub fn from_message(message: &str) -> bool {
        message.contains(Self::MARKER)
    }
}
impl fmt::Display for ArchiveProcessingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(Self::MARKER)
    }
}
impl std::error::Error for ArchiveProcessingFailure {}

/// Every file of a compressed TAR was read, and the end of the archive, which proves them, is
/// damaged or missing: nothing is removed nor replaced because of them.
#[derive(Clone, Copy, Debug)]
pub struct ArchiveUnverified;
impl ArchiveUnverified {
    const MARKER: &str = "Archive content not verified [archive-unverified]";
    pub fn from_message(message: &str) -> bool {
        message.contains(Self::MARKER)
    }
}
impl fmt::Display for ArchiveUnverified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(Self::MARKER)
    }
}
impl std::error::Error for ArchiveUnverified {}

/// An encrypted archive refused its entries: no password yet, or a wrong one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchivePasswordFailure {
    Required,
    Wrong,
}
impl ArchivePasswordFailure {
    const REQUIRED: &str = "Archive password required [archive-password-required]";
    const WRONG: &str = "Archive password rejected [archive-password-wrong]";
    pub fn from_message(message: &str) -> Option<Self> {
        if message.contains(Self::REQUIRED) {
            Some(Self::Required)
        } else if message.contains(Self::WRONG) {
            Some(Self::Wrong)
        } else {
            None
        }
    }
    /// A worker's refusal travels typed. In a worker's text, a refusal can only come
    /// from a name it quotes, an archive entry's for instance: kept readable, it no
    /// longer passes for one.
    pub fn neutralize(text: &str) -> String {
        text.replace("[archive-password-", "(archive-password-")
    }
}
impl fmt::Display for ArchivePasswordFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Required => Self::REQUIRED,
            Self::Wrong => Self::WRONG,
        })
    }
}
impl std::error::Error for ArchivePasswordFailure {}
impl From<ArchivePasswordFailure> for std::io::Error {
    fn from(value: ArchivePasswordFailure) -> Self {
        Self::new(std::io::ErrorKind::InvalidInput, value)
    }
}
impl From<ArchivePasswordFailure> for CommandError {
    fn from(value: ArchivePasswordFailure) -> Self {
        Self::ArchivePassword(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveLimitKind {
    Bytes,
    SourceBytes,
    EncodedBytes,
    Entries,
    Depth,
    Seconds,
    Decoded,
    /// Files and folders kept open at once, all archive operations together.
    OpenFiles,
    /// The targets of the links of an archive, together.
    LinkTargets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveListingFailure {
    MetadataLimit,
    WorkerFailed,
}
impl fmt::Display for ArchiveListingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MetadataLimit => "Archive listing failed [metadata-limit]",
            Self::WorkerFailed => "Archive listing failed [worker-failed]",
        })
    }
}
impl std::error::Error for ArchiveListingFailure {}
impl ArchiveListingFailure {
    pub fn from_message(detail: &str) -> Option<Self> {
        if detail.contains("Archive listing failed [metadata-limit]") {
            Some(Self::MetadataLimit)
        } else if detail.contains("Archive listing failed [worker-failed]") {
            Some(Self::WorkerFailed)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArchiveLimitFailure {
    pub kind: ArchiveLimitKind,
    pub limit: u64,
}
impl fmt::Display for ArchiveLimitFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            ArchiveLimitKind::Bytes => "bytes",
            ArchiveLimitKind::SourceBytes => "source-bytes",
            ArchiveLimitKind::EncodedBytes => "encoded-bytes",
            ArchiveLimitKind::Entries => "entries",
            ArchiveLimitKind::Depth => "depth",
            ArchiveLimitKind::Seconds => "seconds",
            ArchiveLimitKind::Decoded => "decoded",
            ArchiveLimitKind::OpenFiles => "open-files",
            ArchiveLimitKind::LinkTargets => "link-targets",
        };
        write!(f, "Archive limit exceeded [{kind}:{}]", self.limit)
    }
}
/// The same text: the 7z and LZ4 libraries give this form of the errors they meet, and
/// `from_message` must know it there too.
impl fmt::Debug for ArchiveLimitFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for ArchiveLimitFailure {}
impl ArchiveLimitFailure {
    /// Preserve the structured cause through existing string-based operation
    /// status and third-party archive errors. Never guess from ordinary prose.
    pub fn from_message(message: &str) -> Option<Self> {
        let start = message.find("Archive limit exceeded [")?;
        let value = &message[start + "Archive limit exceeded [".len()..];
        let (value, _) = value.split_once(']')?;
        let (kind, limit) = value.split_once(':')?;
        let kind = match kind {
            "bytes" => ArchiveLimitKind::Bytes,
            "source-bytes" => ArchiveLimitKind::SourceBytes,
            "encoded-bytes" => ArchiveLimitKind::EncodedBytes,
            "entries" => ArchiveLimitKind::Entries,
            "depth" => ArchiveLimitKind::Depth,
            "seconds" => ArchiveLimitKind::Seconds,
            "decoded" => ArchiveLimitKind::Decoded,
            "open-files" => ArchiveLimitKind::OpenFiles,
            "link-targets" => ArchiveLimitKind::LinkTargets,
            _ => return None,
        };
        Some(Self {
            kind,
            limit: limit.parse().ok()?,
        })
    }
}

#[derive(Debug)]
pub enum CommandError {
    IoError(String),
    PathNotFound(String),
    AccessDenied(String),
    /// The path is on an encrypted volume still locked (BitLocker).
    VolumeLocked(String),
    PathError(String),
    SystemError(String),
    ArchiveError(String),
    /// Typed so that workers report it as such, never recognized from their text.
    ArchivePassword(ArchivePasswordFailure),
    ArchiveCache(ArchiveCacheIssue),
    HistoryCopy(HistoryCopyFailure),
    HistoryIdentity(HistoryIdentityFailure),
    NewFolderHistory(NewFolderHistoryFailure),
    LinkHistory(LinkHistoryFailure),
    HistoryMove(HistoryMoveFailure),
    HistoryRename(HistoryRenameFailure),
    HistoryUndoRecovery(HistoryUndoRecoveryFailure),
    TrashError(String),
    Other(String),
}

impl std::error::Error for CommandError {}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::IoError(msg) => write!(f, "IO Error: {}", msg),
            CommandError::PathNotFound(path) => write!(f, "Path not found: {}", path),
            CommandError::AccessDenied(path) => write!(f, "Access denied: {}", path),
            CommandError::VolumeLocked(path) => write!(f, "Volume locked: {}", path),
            CommandError::PathError(msg) => write!(f, "Path Error: {}", msg),
            CommandError::SystemError(msg) => write!(f, "System Error: {}", msg),
            CommandError::ArchiveError(msg) => write!(f, "Archive Error: {}", msg),
            CommandError::ArchivePassword(failure) => write!(f, "Archive Error: {failure}"),
            CommandError::ArchiveCache(issue) => issue.fmt(f),
            CommandError::HistoryCopy(failure) => failure.fmt(f),
            CommandError::HistoryIdentity(failure) => failure.fmt(f),
            CommandError::NewFolderHistory(failure) => failure.fmt(f),
            CommandError::LinkHistory(failure) => failure.fmt(f),
            CommandError::HistoryMove(failure) => failure.fmt(f),
            CommandError::HistoryRename(failure) => failure.fmt(f),
            CommandError::HistoryUndoRecovery(failure) => failure.fmt(f),
            CommandError::TrashError(msg) => write!(f, "Trash Error: {}", msg),
            CommandError::Other(msg) => write!(f, "Error: {}", msg),
        }
    }
}

impl From<std::io::Error> for CommandError {
    fn from(err: std::io::Error) -> Self {
        if let Some(failure) = err
            .get_ref()
            .and_then(|error| error.downcast_ref::<HistoryRenameFailure>())
        {
            return Self::HistoryRename(failure.clone());
        }
        if let Some(failure) = err
            .get_ref()
            .and_then(|error| error.downcast_ref::<HistoryUndoRecoveryFailure>())
        {
            return Self::HistoryUndoRecovery(failure.clone());
        }

        if let Some(failure) = err
            .get_ref()
            .and_then(|error| error.downcast_ref::<HistoryMoveFailure>())
        {
            return Self::HistoryMove(failure.clone());
        }

        if let Some(failure) = err
            .get_ref()
            .and_then(|error| error.downcast_ref::<LinkHistoryFailure>())
        {
            return Self::LinkHistory(failure.clone());
        }
        if let Some(failure) = err
            .get_ref()
            .and_then(|error| error.downcast_ref::<NewFolderHistoryFailure>())
        {
            return Self::NewFolderHistory(failure.clone());
        }
        if let Some(failure) = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<HistoryIdentityFailure>())
        {
            return Self::HistoryIdentity(failure.clone());
        }
        if let Some(failure) = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<HistoryCopyFailure>())
        {
            return Self::HistoryCopy(failure.clone());
        }
        if let Some(issue) = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<ArchiveCacheIssue>())
        {
            return Self::ArchiveCache(*issue);
        }
        if let Some(failure) = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<ArchivePasswordFailure>())
        {
            return Self::ArchivePassword(*failure);
        }
        CommandError::IoError(err.to_string())
    }
}

impl From<String> for CommandError {
    fn from(err: String) -> Self {
        CommandError::Other(err)
    }
}

impl From<&str> for CommandError {
    fn from(err: &str) -> Self {
        CommandError::Other(err.to_string())
    }
}

#[cfg(target_os = "windows")]
impl From<windows::core::Error> for CommandError {
    fn from(err: windows::core::Error) -> Self {
        CommandError::SystemError(err.to_string())
    }
}

pub fn history_delete_failure(path: &str, changed: bool) -> CommandError {
    CommandError::TrashError(
        HistoryDeleteFailure {
            changed,
            path: crate::utils::path_text::display(path),
        }
        .to_string(),
    )
}
