use super::*;
#[cfg(target_os = "windows")]
use oxyde_fs::commands::ops::TrashSystemConfig;
use oxyde_platform_api::models::DriveInfo;

mod actions;
mod confirmation;
mod deletion_policy;
#[cfg(not(target_os = "windows"))]
mod linux;
mod moves_back;
#[cfg(target_os = "windows")]
mod render;
#[cfg(target_os = "windows")]
mod settings;
mod unrestored;

pub(crate) use confirmation::render_delete_confirmation;
pub(crate) use deletion_policy::{read_drive_policy, DeletePolicy};
#[cfg(not(target_os = "windows"))]
pub(crate) use linux::{render, TrashSettings};
#[cfg(target_os = "windows")]
pub(crate) use render::render;
pub(super) use unrestored::Unrestored;

#[cfg(target_os = "windows")]
pub(crate) struct TrashSettings {
    drives: Vec<DriveInfo>,
    configs: Vec<TrashSystemConfig>,
    initial: Vec<TrashSystemConfig>,
    selected: usize,
    percent: bool,
    input: Entity<TextInput>,
    value: String,
    value_dirty: bool,
    confirm: bool,
    usage: (u64, u64),
    loading: bool,
    pub(super) busy: bool,
    /// Entered values or saving refused, with the label of the refusal.
    error: Option<(Message, String)>,
    /// The settings could not be read when Properties opened.
    read_error: Option<String>,
    /// Set while the whole Trash empties.
    emptying: bool,
    /// Reading or emptying the Trash contents failed, with the label of the failed step.
    content_error: Option<(Message, String)>,
    pub(super) focus: FocusHandle,
    save_focus: FocusHandle,
}

#[cfg(target_os = "windows")]
impl TrashSettings {
    pub(super) fn request_id(&self) -> EntityId {
        self.input.entity_id()
    }
}

#[cfg(target_os = "windows")]
fn capacity_mb(value: &str, percent: bool, total_bytes: u64) -> Option<u64> {
    let number: u64 = value.parse().ok()?;
    if percent {
        if number > 100 {
            return None;
        }
        if total_bytes == 0 {
            return None;
        }
        let capacity = ((total_bytes as u128 * number as u128) / (100 * 1024 * 1024)) as u64;
        (capacity <= u32::MAX as u64).then_some(capacity)
    } else {
        (number <= u32::MAX as u64).then_some(number)
    }
}

#[cfg(target_os = "windows")]
fn capacity_percent(max_size_mb: u64, total_bytes: u64) -> u64 {
    if total_bytes == 0 {
        return 0;
    }
    let total = total_bytes as u128;
    let scaled = max_size_mb as u128 * 1024 * 1024 * 100;
    ((scaled + total / 2) / total) as u64
}

/// What Properties shows once the whole Trash has emptied: the usage read afterwards, and
/// the failure labelled by its step. A failed emptying wins over a failed reading.
fn emptied_outcome<E: ToString>(
    emptied: Result<(), E>,
    usage: Result<(u64, u64), E>,
) -> (Option<(u64, u64)>, Option<(Message, String)>) {
    let failure = match (&emptied, &usage) {
        (Err(error), _) => Some((Message::TrashEmptyError, error.to_string())),
        (Ok(()), Err(error)) => Some((Message::TrashUsageError, error.to_string())),
        (Ok(()), Ok(_)) => None,
    };
    (usage.ok(), failure)
}

/// What a confirmed delete prompt runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DeleteTarget {
    /// Selected files of a folder, sent to the trash or deleted; `administered` when only an
    /// administrator can, whose deletions are permanent.
    Files { permanent: bool, administered: bool },
    /// Items listed in the trash view, purged; `all` when every listed item is.
    TrashItems { all: bool },
    /// The trash of every volume, emptied from its Properties.
    WholeTrash,
}

pub(crate) struct PendingDelete {
    pub target: DeleteTarget,
    pub paths: Vec<String>,
    /// The duplicates tab the files are deleted from.
    pub copies: Option<duplicate_tab::CopiesToKeep>,
    /// Names shown in the prompt, in the order of `paths`.
    pub names: Vec<String>,
    pub count: u64,
    pub permanent_prompt: bool,
    pub focus: FocusHandle,
    pub confirm_focus: FocusHandle,
}

impl PendingDelete {
    /// Enter sends to the trash, which can be undone; it cancels what deletes for good.
    pub(crate) fn default_focus(&self) -> &FocusHandle {
        if self.permanent_prompt {
            &self.focus
        } else {
            &self.confirm_focus
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "trash_settings/tests/capacity.rs"]
mod tests;

#[cfg(test)]
#[path = "trash_settings/tests/emptying.rs"]
mod emptying_tests;
