//! Windows commands that Oxyde's menu offers beside More options, which then leaves them out.
//!
//! Oxyde offers them on some items only: on the others, such as ejecting a CD drive or
//! extracting a CAB, More options is where they are. Those every menu of Oxyde has are left
//! out when read (`windows_shell/menu_read.rs`).

use super::{ContextMenuContent, OxydeApp};
use crate::i18n::{I18n, Message};
use oxyde_core::utils::archive::ArchiveFormat;
use oxyde_platform_api::models::WinMenuItem;
use std::path::Path;

/// Canonical verbs, and the entries of Oxyde that do the same.
const OWN: [(&str, &[Message]); 7] = [
    ("format", &[Message::FormatDrive]),
    // Ejecting the drive of a disk image unmounts it.
    ("eject", &[Message::EjectDrive, Message::UnmountDiskImage]),
    (
        "disconnectNetworkDrive",
        &[Message::DisconnectThisNetworkDrive],
    ),
    (
        "mount",
        &[Message::MountDiskImage, Message::UnmountDiskImage],
    ),
    ("extract", &[Message::OpExtractTo]),
    ("MakeAvailableOffline", &[Message::CloudKeepOffline]),
    ("MakeAvailableOnline", &[Message::CloudMakeOnlineOnly]),
];

/// `entries` without those Oxyde offers, as `offers` tells.
fn without_own(entries: Vec<WinMenuItem>, offers: impl Fn(Message) -> bool) -> Vec<WinMenuItem> {
    let own = |entry: &WinMenuItem| {
        let verb = entry.verb.as_deref().unwrap_or_default();
        OWN.iter()
            .find(|(own, _)| verb.eq_ignore_ascii_case(own))
            .is_some_and(|(_, messages)| messages.iter().any(|message| offers(*message)))
    };
    entries.into_iter().filter(|entry| !own(entry)).collect()
}

impl OxydeApp {
    /// Leaves out of a Windows menu what the menu open under it offers, or the actions bar
    /// it opens from.
    pub(super) fn without_own_commands(
        &self,
        entries: Vec<WinMenuItem>,
        i18n: &I18n,
    ) -> Vec<WinMenuItem> {
        let Some(root) = self.context_menus.first() else {
            return entries;
        };
        let pinned = self.shell_pins.places(&root.scroll_handle);
        without_own(entries, |message| {
            match &root.content {
                // A pinned row can have the name of Oxyde's own entry.
                ContextMenuContent::Items(items) => {
                    let label = i18n.text(message);
                    let mut items = items.iter().enumerate();
                    items.any(|(index, item)| {
                        item.label == label.as_ref() && !pinned.contains(&index)
                    })
                }
                // Of these commands, the bar only has the extraction.
                ContextMenuContent::NativeItems { path, .. } => {
                    matches!(message, Message::OpExtractTo)
                        && path
                            .iter()
                            .all(|path| ArchiveFormat::from_path(Path::new(path)).is_some())
                }
                _ => false,
            }
        })
    }
}

#[cfg(test)]
#[path = "own_shell_commands/tests/own.rs"]
mod tests;
