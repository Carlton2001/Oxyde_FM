use std::path::PathBuf;
pub enum DocumentTemplate {
    /// `path` is copied as `name`.
    File {
        label: String,
        path: PathBuf,
        name: String,
    },
    /// A subfolder holding at least one template.
    Folder {
        label: String,
        entries: Vec<DocumentTemplate>,
    },
}

pub struct DocumentTemplates {
    /// The user's templates folder, when one is set; it may not exist yet.
    pub folder: Option<PathBuf>,
    pub entries: Vec<DocumentTemplate>,
    /// KDE's templates, read under Plasma only.
    pub desktop_entries: Vec<DocumentTemplate>,
}

/// Automatic cleanup configured by the running desktop; Oxyde only edits its settings.
#[derive(Clone, Debug, PartialEq)]
pub enum TrashRetention {
    Unavailable,
    /// GNOME housekeeping empties items older than `days`, whichever application trashed them.
    Gnome {
        enabled: bool,
        days: u32,
    },
    /// KDE applies these limits when its own applications move files to a trash directory.
    Kde(Vec<KdeTrashLimits>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct KdeTrashLimits {
    pub trash: PathBuf,
    pub use_time_limit: bool,
    pub days: u32,
    pub use_size_limit: bool,
    /// Share of the partition, as in KDE's own settings.
    pub percent: f64,
    pub action: KdeLimitAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KdeLimitAction {
    Warn,
    DeleteOldest,
    DeleteLargest,
}
