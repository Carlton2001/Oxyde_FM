#[derive(Debug, Clone)]
pub struct TrashSystemConfig {
    pub drive_path: String,
    pub max_size_mb: u64,
    /// Whether the drive deletes permanently, by its own setting or by policy.
    pub nuke_on_delete: bool,
    /// The « Do not move deleted files to the Recycle Bin » policy decides for every drive.
    pub forced_by_policy: bool,
}
