//! Formatting a removable volume in Oxyde's own window (Windows): the choices the window
//! offers and the request it makes, checked on any platform. The platform formats
//! (`Volumes::format_volume`); Linux leaves formatting to its disk utility.
pub mod layout;

use serde::{Deserialize, Serialize};

/// Windows refuses to format FAT32 above this size; Oxyde writes those volumes itself.
pub const FAT32_SYSTEM_LIMIT: u64 = 32 * GIB;
/// The most clusters a FAT32 volume can count, and the fewest that make it FAT32.
const FAT32_MAX_CLUSTERS: u64 = 0x0FFF_FFF5;
const FAT32_MIN_CLUSTERS: u64 = 65_525;
const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystem {
    ExFat,
    Fat32,
    Ntfs,
}

impl FileSystem {
    pub const ALL: [Self; 3] = [Self::ExFat, Self::Fat32, Self::Ntfs];

    /// The name Windows shows and `FormatEx` takes.
    pub fn name(self) -> &'static str {
        match self {
            Self::ExFat => "exFAT",
            Self::Fat32 => "FAT32",
            Self::Ntfs => "NTFS",
        }
    }

    /// Characters a volume name may hold: FAT keeps 11 bytes, exFAT 11 UTF-16 units, NTFS 32.
    pub fn label_limit(self) -> usize {
        match self {
            Self::ExFat | Self::Fat32 => 11,
            Self::Ntfs => 32,
        }
    }

    fn forbidden(self, character: char) -> bool {
        character.is_control()
            || match self {
                // Windows refuses these in FAT32 and exFAT names alike (`FormatEx` reports a
                // bad label and leaves the volume unnamed); NTFS takes any.
                Self::Fat32 | Self::ExFat => "\"*+,./:;<=>?[\\]|".contains(character),
                Self::Ntfs => false,
            }
    }

    /// Whether the volume is big enough, and not too big, for this format.
    pub fn fits(self, volume_bytes: u64) -> bool {
        !cluster_sizes(self, volume_bytes).is_empty()
    }
}

/// The partition table a whole-disk reset writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartitionScheme {
    Mbr,
    Gpt,
}

/// Where a whole-disk reset puts its single partition, as offset and length: from 1 MiB,
/// as Windows does, to the last whole MiB before the disk's last one, which keeps room
/// for GPT's backup table.
pub fn disk_partition(disk_bytes: u64) -> (u64, u64) {
    let end = disk_bytes.saturating_sub(MIB) / MIB * MIB;
    (MIB, end.saturating_sub(MIB))
}

impl PartitionScheme {
    pub const ALL: [Self; 2] = [Self::Mbr, Self::Gpt];

    /// MBR addresses 2 TiB with 512-byte sectors.
    pub fn fits(self, disk_bytes: u64, sector_bytes: u32) -> bool {
        match self {
            Self::Mbr => disk_bytes <= u64::from(u32::MAX) * u64::from(sector_bytes.max(512)),
            Self::Gpt => true,
        }
    }
}

/// What the volume is for, which sets the fields below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Usage {
    /// Computers of every system, files of any size.
    Universal,
    /// Car radios, TVs, consoles, 3D printers and firmware, which read FAT32 only.
    Devices,
    /// Windows only, with permissions and journaling.
    Windows,
    /// Fields changed by hand.
    Custom,
}

impl Usage {
    pub const PRESETS: [Self; 3] = [Self::Universal, Self::Devices, Self::Windows];

    pub fn file_system(self) -> Option<FileSystem> {
        match self {
            Self::Universal => Some(FileSystem::ExFat),
            Self::Devices => Some(FileSystem::Fat32),
            Self::Windows => Some(FileSystem::Ntfs),
            Self::Custom => None,
        }
    }

    /// The preset these settings match, with the default allocation unit.
    pub fn of(file_system: FileSystem, cluster_bytes: Option<u32>) -> Self {
        if cluster_bytes.is_some() {
            return Self::Custom;
        }
        Self::PRESETS
            .into_iter()
            .find(|usage| usage.file_system() == Some(file_system))
            .unwrap_or(Self::Custom)
    }

    /// The preset offered first for a volume: the one Windows would pick, exFAT unless
    /// the volume is small enough for FAT32 to be Windows' default.
    pub fn initial(volume_bytes: u64) -> Self {
        if volume_bytes <= FAT32_SYSTEM_LIMIT && FileSystem::Fat32.fits(volume_bytes) {
            Self::Devices
        } else {
            Self::Universal
        }
    }
}

/// The allocation unit Windows picks by default.
pub fn default_cluster(file_system: FileSystem, volume_bytes: u64) -> u32 {
    let size = volume_bytes;
    let preferred = match file_system {
        FileSystem::Fat32 => match size {
            s if s <= 64 * MIB => 512,
            s if s <= 128 * MIB => 1024,
            s if s <= 256 * MIB => 2048,
            s if s <= 8 * GIB => 4096,
            s if s <= 16 * GIB => 8192,
            s if s <= 32 * GIB => 16384,
            _ => 32768,
        },
        FileSystem::ExFat => match size {
            s if s <= 256 * MIB => 4096,
            s if s <= 32 * GIB => 32768,
            _ => 131_072,
        },
        FileSystem::Ntfs => match size {
            s if s <= 16 * 1024 * GIB => 4096,
            s if s <= 32 * 1024 * GIB => 8192,
            _ => 65536,
        },
    };
    // A volume too big for the usual unit takes the smallest that fits.
    let sizes = cluster_sizes(file_system, volume_bytes);
    sizes
        .iter()
        .copied()
        .find(|cluster| *cluster >= preferred)
        .or_else(|| sizes.last().copied())
        .unwrap_or(preferred)
}

/// The allocation units the window offers for this volume, smallest first.
pub fn cluster_sizes(file_system: FileSystem, volume_bytes: u64) -> Vec<u32> {
    let (smallest, largest) = match file_system {
        FileSystem::Fat32 => (512u32, 65536u32),
        // Windows offers up to 32 MiB; past 1 MiB a cluster only wastes space on a stick.
        FileSystem::ExFat => (4096, 1024 * 1024),
        FileSystem::Ntfs => (512, 65536),
    };
    let mut sizes = Vec::new();
    let mut cluster = smallest;
    while cluster <= largest {
        let clusters = match file_system {
            // Two FATs of 4 bytes per cluster, and the reserved and aligned start, take
            // their share: near the lower bound, that decides.
            FileSystem::Fat32 => volume_bytes.saturating_sub(MIB) / (u64::from(cluster) + 8),
            _ => volume_bytes / u64::from(cluster),
        };
        let valid = match file_system {
            FileSystem::Fat32 => (FAT32_MIN_CLUSTERS..FAT32_MAX_CLUSTERS).contains(&clusters),
            // exFAT and NTFS count clusters on 32 bits.
            FileSystem::ExFat => clusters >= 16 && clusters <= u64::from(u32::MAX) - 11,
            FileSystem::Ntfs => clusters >= 256 && clusters < u64::from(u32::MAX),
        };
        if valid {
            sizes.push(cluster);
        }
        cluster *= 2;
    }
    sizes
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelProblem {
    TooLong { limit: usize },
    Character(char),
}

/// The name as it will be written, or what keeps it from being one. FAT stores names
/// in capitals, as Windows writes them.
pub fn check_label(file_system: FileSystem, label: &str) -> Result<String, LabelProblem> {
    let label = label.trim_end();
    if let Some(character) = label.chars().find(|c| file_system.forbidden(*c)) {
        return Err(LabelProblem::Character(character));
    }
    let length = label.encode_utf16().count();
    let limit = file_system.label_limit();
    if length > limit {
        return Err(LabelProblem::TooLong { limit });
    }
    Ok(match file_system {
        FileSystem::Fat32 => label.to_uppercase(),
        _ => label.to_string(),
    })
}

/// What a format request asks of a volume, once the window confirmed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatRequest {
    /// The drive root, `F:\`.
    pub root: String,
    /// The disk holding it and the volume's size when the window read them, so that the
    /// format refuses a stick replaced meanwhile under the same letter.
    pub disk_number: Option<u32>,
    pub volume_bytes: u64,
    pub file_system: FileSystem,
    /// `None` takes the default allocation unit.
    pub cluster_bytes: Option<u32>,
    pub label: String,
    pub quick: bool,
    /// Dismounts the volume even though programs hold it: their open files become
    /// invalid. Oxyde's own watches never count.
    #[serde(default)]
    pub force: bool,
    /// Checks the medium's real capacity before formatting it (`capacity`).
    #[serde(default)]
    pub verify: bool,
    /// Resets the whole disk first: every volume of it erased, then a single partition
    /// in this scheme (`disk_partition`), which `volume_bytes` then measures.
    #[serde(default)]
    pub disk: Option<PartitionScheme>,
    /// The disk's size when the window read it, checked again before resetting it.
    #[serde(default)]
    pub disk_bytes: u64,
    /// The serial number of the volume the window showed, when it has one.
    #[serde(default)]
    pub volume_serial: Option<u32>,
    /// The MBR signature or GPT identifier of the disk the window showed, when it has one.
    #[serde(default)]
    pub disk_id: Option<String>,
    /// The window the elevation prompt of a disk reset sits over (Windows).
    #[serde(default)]
    pub owner: Option<u64>,
}

impl FormatRequest {
    /// Windows' own formatter stops at 32 GiB for FAT32: Oxyde writes those itself.
    pub fn writes_fat32_itself(&self) -> bool {
        self.file_system == FileSystem::Fat32 && self.volume_bytes > FAT32_SYSTEM_LIMIT
    }

    /// Whether a volume of serial number `serial` may be the one the window showed: two
    /// sticks of a model share their size. Unknown on either side, it tells nothing.
    pub fn same_volume(&self, serial: Option<u32>) -> bool {
        self.volume_serial
            .zip(serial)
            .is_none_or(|(shown, found)| shown == found)
    }

    /// As `same_volume`, for a disk identified as `id`.
    pub fn same_disk(&self, id: Option<&str>) -> bool {
        self.disk_id
            .as_deref()
            .zip(id)
            .is_none_or(|(shown, found)| shown == found)
    }
}

/// What a removable volume is, read when the window opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatTarget {
    pub root: String,
    pub label: String,
    pub file_system: Option<String>,
    pub volume_bytes: u64,
    pub disk_number: Option<u32>,
    pub disk_bytes: u64,
    pub sector_bytes: u32,
    /// As in `FormatRequest`.
    pub volume_serial: Option<u32>,
    pub disk_id: Option<String>,
    pub disk_model: Option<String>,
    pub usb: bool,
    pub scheme: Option<PartitionScheme>,
    /// The other lettered volumes of the same disk.
    pub other_volumes: Vec<String>,
    /// The medium refuses writes (a locked SD card).
    pub write_protected: bool,
    /// Every partition of the disk, this volume's included; empty when unread.
    pub partitions: Vec<layout::DiskPartition>,
}

/// Who keeps a volume from being locked, Oxyde itself left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VolumeUsers {
    /// Executable names, sorted.
    pub programs: Vec<String>,
    /// The volume is held by a program Oxyde cannot look into (another user's, or one
    /// run as administrator).
    pub unidentified: bool,
}

impl VolumeUsers {
    pub fn busy(&self) -> bool {
        !self.programs.is_empty() || self.unidentified
    }
}

/// What a format is doing, for its progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormatStage {
    /// Locking and dismounting the volume.
    Preparing,
    /// Checking the medium's real capacity, in blocks.
    Verifying,
    /// Writing the new file system.
    Formatting,
    /// Mounting it again and reading its name back.
    Finishing,
}

/// Where a format reports, and learns it is cancelled.
pub trait FormatProgress: Sync {
    /// `done` of `total`, in the stage's own unit (percent or bytes).
    fn report(&self, stage: FormatStage, done: u64, total: u64);
    fn cancelled(&self) -> bool;
}

/// Why a format failed, kept through the operation's text status as
/// `Volume format failed [kind]: detail` for the window to say it in its language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatFailure {
    Cancelled,
    /// Programs keep files open on the volume, named when Oxyde could find them.
    Busy(Vec<String>),
    WriteProtected,
    NoMedia,
    AccessDenied,
    /// The volume under the letter is no longer the one the window showed.
    Replaced,
    /// The size does not suit the format or the allocation unit.
    Size,
    Label,
    /// The medium keeps only its first `usable` bytes of the `total` it claims.
    Capacity {
        usable: u64,
        total: u64,
    },
    Other(String),
}

const FAILURE_PREFIX: &str = "Volume format failed [";

impl FormatFailure {
    fn kind(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Busy(_) => "busy",
            Self::WriteProtected => "write-protected",
            Self::NoMedia => "no-media",
            Self::AccessDenied => "access-denied",
            Self::Replaced => "replaced",
            Self::Size => "size",
            Self::Label => "label",
            Self::Capacity { .. } => "capacity",
            Self::Other(_) => "other",
        }
    }

    /// The failure a status text holds, with its detail.
    pub fn from_message(message: &str) -> Option<(Self, String)> {
        let rest = message.strip_prefix(FAILURE_PREFIX)?;
        let (kind, detail) = rest
            .split_once("]: ")
            .unwrap_or((rest.trim_end_matches(']'), ""));
        let failure = match kind {
            "cancelled" => Self::Cancelled,
            "busy" => Self::Busy(
                detail
                    .split(", ")
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .collect(),
            ),
            "write-protected" => Self::WriteProtected,
            "no-media" => Self::NoMedia,
            "access-denied" => Self::AccessDenied,
            "replaced" => Self::Replaced,
            "size" => Self::Size,
            "label" => Self::Label,
            "capacity" => {
                let (usable, total) = detail.split_once('/')?;
                Self::Capacity {
                    usable: usable.parse().ok()?,
                    total: total.parse().ok()?,
                }
            }
            "other" => Self::Other(detail.to_string()),
            _ => return None,
        };
        Some((failure, detail.to_string()))
    }
}

impl std::fmt::Display for FormatFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let detail = match self {
            Self::Other(detail) => detail.clone(),
            Self::Busy(programs) => programs.join(", "),
            Self::Capacity { usable, total } => format!("{usable}/{total}"),
            _ => String::new(),
        };
        write!(formatter, "{FAILURE_PREFIX}{}]: {detail}", self.kind())
    }
}

impl std::error::Error for FormatFailure {}

#[cfg(test)]
#[path = "volume_format/tests/plan.rs"]
mod tests;
