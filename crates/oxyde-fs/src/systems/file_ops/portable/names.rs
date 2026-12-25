//! Names from one side to the other: a phone takes characters Windows refuses.
use crate::models::ConflictAction;
use crate::systems::copy_output::temporary_name;
use std::ffi::OsStr;

/// The name `name` takes in a folder of the computer.
#[cfg(target_os = "windows")]
pub(crate) fn local(name: &str) -> String {
    let mut local: String = name
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    // Windows drops the dots and the spaces ending a name.
    let kept = local.trim_end_matches(['.', ' ']).len();
    let dropped = local[kept..].len();
    local.replace_range(kept.., &"_".repeat(dropped));
    let stem = local.split('.').next().unwrap_or_default().trim_end();
    if is_device(stem) {
        local.insert(0, '_');
    }
    local
}

#[cfg(target_os = "windows")]
fn is_device(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn local(name: &str) -> String {
    match name {
        "." | ".." => name.replace('.', "_"),
        name => name.replace(['/', '\0'], "_"),
    }
}

/// A name beside `name` for a file not finished yet, or for the one it replaces.
pub(super) fn beside(name: &str) -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    temporary_name(OsStr::new(name), &suffix[..6])
        .to_string_lossy()
        .into_owned()
}

/// What becomes of an item whose name is taken by `existing`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Taken {
    Free,
    Merge,
    Replace,
    Skip,
    /// Asked to replace a folder by a file, or the reverse.
    Clash,
}

impl Taken {
    /// `folder` tells the item and what bears its name; None when nothing does.
    pub(super) fn by(
        folder: bool,
        existing: Option<bool>,
        decision: Option<ConflictAction>,
    ) -> Self {
        match existing {
            None => Self::Free,
            Some(true) if folder => Self::Merge,
            Some(_) if decision != Some(ConflictAction::Replace) => Self::Skip,
            Some(existing) if existing != folder => Self::Clash,
            Some(_) => Self::Replace,
        }
    }
}

#[cfg(test)]
#[path = "tests/names.rs"]
mod tests;
