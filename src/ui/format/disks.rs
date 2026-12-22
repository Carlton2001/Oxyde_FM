//! How the physical disk behind a volume is named.
use crate::ui::i18n::{FluentArgs, I18n, Message};
use oxyde_platform_api::models::DriveInfo;

/// The disk as the system addresses it: « Disk #1 » on Windows, its device node
/// (`/dev/nvme1n1`) on Linux.
pub fn physical_disk(drive: &DriveInfo, i18n: &I18n) -> Option<String> {
    let id = drive.physical_id.as_deref()?;
    if !cfg!(target_os = "windows") {
        return Some(id.to_string());
    }
    let number = id
        .trim_start_matches("Disk")
        .trim_start_matches("DISK")
        .trim()
        .trim_start_matches('#');
    let mut args = FluentArgs::new();
    args.set("disk", number);
    Some(
        i18n.text_with_args(Message::DuplicateDisk, &args)
            .to_string(),
    )
}

/// The disk's model then its address, « Corsair MP600 CORE XT · /dev/nvme1n1 »,
/// as far as they are known.
pub fn disk_description(drive: &DriveInfo, i18n: &I18n) -> Option<String> {
    let parts: Vec<String> = [drive.disk_model.clone(), physical_disk(drive, i18n)]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}
