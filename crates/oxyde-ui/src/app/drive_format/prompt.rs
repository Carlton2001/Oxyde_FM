//! The choices of the Format window and the request they make. Choosing a usage sets the
//! file system and the allocation unit; changing those by hand shows « Custom ».
use crate::components::input::TextInput;
use gpui::*;
use oxyde_platform_api::commands::volume_format::{
    check_label, cluster_sizes, disk_partition, FileSystem, FormatRequest, FormatTarget,
    LabelProblem, PartitionScheme, Usage, VolumeUsers,
};
use oxyde_platform_api::models::DriveInfo;

/// The lists of the window, one open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormatMenu {
    Partitions,
    Usage,
    FileSystem,
    Cluster,
}

impl FormatMenu {
    pub(crate) const ALL: [Self; 4] = [
        Self::Partitions,
        Self::Usage,
        Self::FileSystem,
        Self::Cluster,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// The controls the keyboard reaches, in Tab order after the lists and the name.
pub(crate) const QUICK: usize = 4;
pub(crate) const VERIFY: usize = 5;
pub(crate) const CANCEL: usize = 6;
pub(crate) const SUBMIT: usize = 7;

pub(crate) struct FormatPrompt {
    /// Tells a reading of the drive from one for an earlier window.
    pub revision: u64,
    pub drive: DriveInfo,
    /// What the drive is, once read in the background.
    pub target: Option<FormatTarget>,
    pub read_error: Option<String>,
    /// Resets the whole disk to a single partition in this scheme.
    pub partitions: Option<PartitionScheme>,
    pub usage: Usage,
    pub file_system: FileSystem,
    /// `None` takes the default unit.
    pub cluster: Option<u32>,
    pub label: Entity<TextInput>,
    pub label_text: String,
    pub quick: bool,
    /// Checks the real capacity first.
    pub verify: bool,
    /// Asking whether programs hold the volume, after Format was pressed.
    pub checking: bool,
    /// The programs found holding it: Format then dismounts it anyway.
    pub users: Option<VolumeUsers>,
    pub menu: Option<FormatMenu>,
    pub bounds: [Option<Bounds<Pixels>>; 4],
    pub focus: FocusHandle,
    /// The four lists, then Quick format, the capacity check, Cancel and Format.
    pub controls: [FocusHandle; 8],
}

impl FormatPrompt {
    /// The size of the volume formatted: the one there, or the one a disk reset makes.
    pub(crate) fn volume_bytes(&self) -> u64 {
        match (&self.target, self.partitions) {
            (Some(target), Some(_)) => disk_partition(target.disk_bytes).1,
            (Some(target), None) => target.volume_bytes,
            (None, _) => self.drive.total_bytes,
        }
    }

    /// Whether the disk can be reset: its number and size are known.
    pub(crate) fn can_reset_disk(&self) -> bool {
        self.target
            .as_ref()
            .is_some_and(|target| target.disk_number.is_some() && target.disk_bytes > 0)
    }

    /// Keeps the partitions or resets the disk; the usage follows the new size.
    pub(crate) fn choose_partitions(&mut self, partitions: Option<PartitionScheme>) {
        if self.partitions != partitions {
            // « Format anyway » named the programs of other volumes than those now erased.
            self.users = None;
        }
        self.partitions = partitions;
        if !self.file_system.fits(self.volume_bytes()) {
            self.choose_usage(Usage::initial(self.volume_bytes()));
        } else {
            self.choose_file_system(self.file_system);
        }
    }

    pub(crate) fn choose_usage(&mut self, usage: Usage) {
        if let Some(file_system) = usage.file_system() {
            self.file_system = file_system;
            self.cluster = None;
        }
        self.usage = usage;
    }

    pub(crate) fn choose_file_system(&mut self, file_system: FileSystem) {
        self.file_system = file_system;
        // A unit the new format cannot take goes back to the default.
        if self.cluster.is_some_and(|cluster| {
            !cluster_sizes(file_system, self.volume_bytes()).contains(&cluster)
        }) {
            self.cluster = None;
        }
        self.usage = Usage::of(self.file_system, self.cluster);
    }

    pub(crate) fn choose_cluster(&mut self, cluster: Option<u32>) {
        self.cluster = cluster;
        self.usage = Usage::of(self.file_system, self.cluster);
    }

    pub(crate) fn label_problem(&self) -> Option<LabelProblem> {
        check_label(self.file_system, &self.label_text).err()
    }

    /// The window showed who holds the volume: pressing Format again formats anyway.
    pub(crate) fn forces(&self) -> bool {
        self.users.as_ref().is_some_and(VolumeUsers::busy)
    }

    /// The request the Format button makes, when the drive is read and the choices fit it.
    pub(crate) fn request(&self) -> Option<FormatRequest> {
        let target = self.target.as_ref()?;
        if target.write_protected
            || !self.file_system.fits(self.volume_bytes())
            || self.label_problem().is_some()
            || self.partitions.is_some_and(|scheme| {
                !self.can_reset_disk() || !scheme.fits(target.disk_bytes, target.sector_bytes)
            })
        {
            return None;
        }
        Some(FormatRequest {
            root: target.root.clone(),
            disk_number: target.disk_number,
            volume_bytes: self.volume_bytes(),
            file_system: self.file_system,
            cluster_bytes: self.cluster,
            label: self.label_text.trim_end().to_string(),
            quick: self.quick,
            force: self.forces(),
            verify: self.verify,
            disk: self.partitions,
            disk_bytes: target.disk_bytes,
            volume_serial: target.volume_serial,
            disk_id: target.disk_id.clone(),
            owner: None,
        })
    }
}
