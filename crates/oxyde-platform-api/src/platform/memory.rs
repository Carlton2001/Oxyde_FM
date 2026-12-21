//! Process-local counters; virtual region totals are not resident RAM totals.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMemorySnapshot {
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub private_committed_bytes: u64,
    pub mapped_committed_bytes: u64,
    pub image_committed_bytes: u64,
    pub reserved_bytes: u64,
    pub icon_cache_entries_bytes: Option<(usize, usize)>,
}
